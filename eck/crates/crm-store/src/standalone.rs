//! The embedded implementation: our service's own SurrealDB, in memory or in
//! a SurrealKV directory on disk (ARCHITECTURE D10, "standalone").

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;
use std::sync::Mutex as StdMutex;
use std::time::Duration;

use async_trait::async_trait;
use surrealdb::engine::local::{Db, Mem, SurrealKv};
use surrealdb::types::{
    Number, Object, QueryError, RecordId, RecordIdKey, RecordIdKeyRange, SurrealValue, Value,
};
use surrealdb::Surreal;
use tokio::sync::Mutex;
use uuid::Uuid;

mod auth;

use crate::index;
use crate::key::table_of;
use crate::schema::{
    DATABASE, DEFINITIONS, META_DEFINITIONS, NAMESPACE, OBJECT_TABLES, SCHEMA_VERSION,
};
use crate::{
    Applied, Bindings, Change, Conflict, ConflictReason, Data, Event, EventKind, ImportMark,
    IndexSpec, IndexState, RecordKey, SeedRecord, StateChange, StateChangeWritten, StateImport,
    StateMark, StateWriteError, StateWritten, Store, StoreError, WriteBatch,
};

const EVENT_TABLE: &str = "crm_event";

const CLOSE_TIMEOUT: Duration = Duration::from_secs(300);

/// Waits until the engine of a dropped store has let go of its directory.
/// Dropping only starts the shutdown; the engine releases its `LOCK` file as
/// the last step of it, after the last write.
pub async fn wait_until_closed(path: &Path) -> Result<(), StoreError> {
    let lock = path.join("LOCK");
    let started = std::time::Instant::now();
    loop {
        match std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(&lock)
        {
            Ok(file) if file.try_lock().is_ok() => return Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            _ if started.elapsed() > CLOSE_TIMEOUT => {
                return Err(StoreError::Unavailable(format!(
                    "the store at {} is still held {} s after it was dropped",
                    path.display(),
                    CLOSE_TIMEOUT.as_secs()
                )))
            }
            _ => tokio::time::sleep(Duration::from_millis(20)).await,
        }
    }
}

/// Does an engine hold the store directory at this moment? One look, no wait,
/// and it only reads: a `LOCK` file that is not there is not made.
pub fn is_held(path: &Path) -> std::io::Result<bool> {
    let lock = match std::fs::File::open(path.join("LOCK")) {
        Ok(lock) => lock,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        Err(e) => return Err(e),
    };
    match lock.try_lock() {
        Ok(()) => Ok(false),
        Err(std::fs::TryLockError::WouldBlock) => Ok(true),
        Err(std::fs::TryLockError::Error(e)) => Err(e),
    }
}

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
    /// Serialises every write of the identity tables (`AuthStore`) from the start of its transaction
    /// to its commit, so a compare-and-set is applied to the row as the last commit left it.
    auth_lock: Mutex<()>,
    /// Tables of objects this store has seen defined (by `ensure_object`, by
    /// a committed `apply`, or by a look at the database), so that the
    /// idempotent definition runs once per table, not once per batch. Only a
    /// cache: the database is the truth, and a definition is `IF NOT EXISTS`.
    known_tables: StdMutex<HashSet<String>>,
    /// A fault to put at the next commit of a state change (tests only, through [`StandaloneStore::inject_commit_fault`]):
    /// taken by that commit, so it acts once.
    commit_fault: StdMutex<Option<CommitFault>>,
}

/// A fault put at the commit of a state change, to test what the store does when the commit's outcome is not what it was
/// told (WP-064 stage 3, part C). Never set outside tests.
#[doc(hidden)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommitFault {
    /// The transaction commits, and the commit reports an error that is not a conflict (an acknowledgement lost).
    AfterCommit,
    /// The transaction is cancelled, and the commit reports an error that is not a conflict.
    WithoutCommit,
    /// The transaction commits, the commit reports an error, and the mark cannot be read again.
    AfterCommitRereadFails,
    /// The transaction is cancelled, and the commit reports a conflict (typed).
    Conflict,
    /// The transaction commits, and the commit reports a conflict (typed): what the commit says is not what happened.
    ConflictAfterCommit,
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
        Self::init(db, options, true).await
    }

    /// A store that is already there: the directory must exist and hold the
    /// files of a SurrealKV database, and its `crm_meta:store` row must exist.
    /// **Nothing is created** - not the directory, not the files, not the
    /// row (the engine itself creates whatever is missing, so the checks come
    /// first and a directory that fails them is never handed to it). The
    /// error says what is wrong. The reader of a store that is not to be
    /// changed (a gateway) opens it so; the importer, which makes stores,
    /// uses [`StandaloneStore::open`].
    pub async fn open_existing(path: &Path, options: Options) -> Result<Self, StoreError> {
        if !path.exists() {
            return Err(StoreError::Unavailable(format!(
                "there is no store at {}: the directory does not exist",
                path.display()
            )));
        }
        if !path.is_dir() {
            return Err(StoreError::Unavailable(format!(
                "there is no store at {}: it is not a directory",
                path.display()
            )));
        }
        if !path.join("manifest").exists() {
            return Err(StoreError::Unavailable(format!(
                "there is no store at {}: the directory holds no SurrealKV database (no `manifest`)",
                path.display()
            )));
        }
        let db = Surreal::new::<SurrealKv>(path.to_path_buf())
            .await
            .map_err(unavailable)?;
        Self::init(db, options, false).await
    }

    /// A store in memory, gone when dropped. For tests.
    pub async fn in_memory(options: Options) -> Result<Self, StoreError> {
        let db = Surreal::new::<Mem>(()).await.map_err(unavailable)?;
        Self::init(db, options, true).await
    }

    async fn init(db: Surreal<Db>, options: Options, create: bool) -> Result<Self, StoreError> {
        db.use_ns(NAMESPACE)
            .use_db(DATABASE)
            .await
            .map_err(unavailable)?;
        if !create && !has_meta_row(&db).await {
            return Err(StoreError::Unavailable(
                "the directory holds a database that is not one of ours (no `crm_meta:store`)"
                    .into(),
            ));
        }
        define(&db, META_DEFINITIONS).await?;
        let mut meta = db
            .query("SELECT origin, schema, seq FROM crm_meta:store")
            .await
            .map_err(unavailable)?;
        let rows = into_rows(meta.take::<Value>(0).map_err(unavailable)?)?;
        let origin =
            match rows.into_iter().next() {
                Some(Value::Object(row)) => {
                    let schema = get_int(&row, "schema")?;
                    if schema > SCHEMA_VERSION {
                        return Err(StoreError::Unavailable(format!(
                            "the store has schema {schema}; this code knows up to {SCHEMA_VERSION}"
                        )));
                    }
                    if schema < SCHEMA_VERSION {
                        return Err(StoreError::Unavailable(format!(
                            "the store has schema {schema}, the layout with one shared crm_record \
                         table; this code writes schema {SCHEMA_VERSION}, a table per object, \
                         and does not migrate"
                        )));
                    }
                    get_string(&row, "origin")?
                }
                Some(other) => {
                    return Err(StoreError::Unavailable(format!(
                        "crm_meta:store is not an object: {other:?}"
                    )))
                }
                None if !create => return Err(StoreError::Unavailable(
                    "the directory holds a database that is not one of ours (no `crm_meta:store`)"
                        .into(),
                )),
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
            commit_fault: StdMutex::new(None),
            auth_lock: Mutex::new(()),
            known_tables: StdMutex::new(HashSet::new()),
        })
    }

    fn is_known(&self, table: &str) -> bool {
        self.known_tables
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .contains(table)
    }

    fn remember(&self, tables: impl IntoIterator<Item = String>) {
        self.known_tables
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .extend(tables);
    }

    /// Is the table of an object defined? The cache first, then the database
    /// (`INFO FOR DB` lists the tables; `INFO FOR TABLE` of a missing table
    /// answers with empty lists, not an error).
    async fn table_defined(&self, table: &str) -> Result<bool, StoreError> {
        if self.is_known(table) {
            return Ok(true);
        }
        let mut info = self.db.query("INFO FOR DB").await.map_err(db_error)?;
        let info = info.take::<Value>(0).map_err(db_error)?.into_json_value();
        let defined = info["tables"].get(table).is_some();
        if defined {
            self.remember([table.to_string()]);
        }
        Ok(defined)
    }

    /// The indexes of a table that this crate defined, with their states,
    /// read from the database.
    async fn table_indexes(&self, table: &str) -> Result<Vec<(IndexSpec, IndexState)>, StoreError> {
        let mut info = self
            .db
            .query("INFO FOR TABLE $t STRUCTURE")
            .bind(("t", table.to_string()))
            .await
            .map_err(db_error)?;
        let info = info.take::<Value>(0).map_err(db_error)?.into_json_value();
        let mut found = Vec::new();
        for ix in info["indexes"].as_array().into_iter().flatten() {
            let (Some(name), Some(cols)) = (ix["name"].as_str(), ix["cols"].as_array()) else {
                continue;
            };
            let cols: Option<Vec<String>> = cols
                .iter()
                .map(|c| c.as_str().map(str::to_string))
                .collect();
            let Some(spec) =
                cols.and_then(|cols| index::recognise(name, ix["comment"].as_str(), &cols))
            else {
                continue;
            };
            let state = self.index_state(table, name).await?;
            found.push((spec, state));
        }
        Ok(found)
    }

    /// `INFO FOR INDEX`: `building.status` is `started` and `indexing` while
    /// the build runs, `ready` when it is over, `error` if it failed.
    async fn index_state(&self, table: &str, name: &str) -> Result<IndexState, StoreError> {
        let mut info = self
            .db
            .query("INFO FOR INDEX $n ON $t")
            .bind(("n", name.to_string()))
            .bind(("t", table.to_string()))
            .await
            .map_err(db_error)?;
        let info = info.take::<Value>(0).map_err(db_error)?.into_json_value();
        match info["building"]["status"].as_str() {
            Some("ready") => Ok(IndexState::Ready),
            Some("error") => Err(StoreError::Unavailable(format!(
                "the build of index {name} failed: {}",
                info["building"]
            ))),
            Some(_) => Ok(IndexState::Building),
            None => Err(StoreError::Unavailable(format!(
                "INFO FOR INDEX {name} has no status: {info}"
            ))),
        }
    }

    /// Runs a query of `apply` or `events_after`. These are not bounded by
    /// `query_timeout`, which the package defines for reads.
    async fn run(
        &self,
        query: surrealdb::method::Query<'_, Db>,
    ) -> Result<surrealdb::IndexedResults, StoreError> {
        query.await.map_err(db_error)
    }

    /// Puts a fault at the next commit of a state change (tests only; see [`CommitFault`]).
    #[doc(hidden)]
    pub fn inject_commit_fault(&self, fault: CommitFault) {
        *self.commit_fault.lock().unwrap_or_else(|e| e.into_inner()) = Some(fault);
    }

    /// The commit of a state change's transaction, or the fault a test put there.
    async fn commit_state(
        &self,
        tx: surrealdb::method::Transaction<Db>,
        fault: Option<CommitFault>,
    ) -> Result<(), surrealdb::Error> {
        let lost =
            || surrealdb::Error::thrown("injected: the commit's acknowledgement was lost".into());
        let conflict = || {
            surrealdb::Error::query(
                "This transaction can be retried".into(),
                QueryError::TransactionConflict,
            )
        };
        match fault {
            None => tx.commit().await.map(|_| ()),
            Some(CommitFault::AfterCommit | CommitFault::AfterCommitRereadFails) => {
                tx.commit().await?;
                Err(lost())
            }
            Some(CommitFault::WithoutCommit) => {
                tx.cancel().await?;
                Err(lost())
            }
            Some(CommitFault::Conflict) => {
                tx.cancel().await?;
                Err(conflict())
            }
            Some(CommitFault::ConflictAfterCommit) => {
                tx.commit().await?;
                Err(conflict())
            }
        }
    }

    /// After ANY error of the commit (`why`, a conflict included: a retry is safe only after a confirmed abort, and "the commit
    /// said conflict" is only what the commit said): the mark is read again. It holds the change's id - the change landed, and
    /// `written` is what it wrote; it is as the change expected it - nothing landed: `Moved` if the commit said conflict, the
    /// fault otherwise; it moved otherwise - `Moved`; it cannot be read - the outcome is `Unknown`.
    async fn reconcile(
        &self,
        change: &StateChange,
        written: StateChangeWritten,
        why: &StateWriteError,
        fault: Option<CommitFault>,
    ) -> Result<StateChangeWritten, StateWriteError> {
        let reread = if fault == Some(CommitFault::AfterCommitRereadFails) {
            Err(StoreError::Unavailable(
                "injected: the mark cannot be read".into(),
            ))
        } else {
            crate::state::read_state_mark(self).await
        };
        match reread {
            Ok(Some(mark)) if mark.change.as_deref() == Some(change.id.as_str()) => {
                tracing::warn!(change = %change.id, %why, "the commit of a state change reported an error, and the change landed");
                Ok(written)
            }
            Ok(Some(mark))
                if mark.generation == change.expect_generation
                    && mark.revision == change.expect_revision =>
            {
                Err(match why {
                    StateWriteError::Fault(e) => StateWriteError::Fault(StoreError::Unavailable(
                        format!("the commit failed and nothing landed (the mark is as it was): {e}"),
                    )),
                    other => other.clone(),
                })
            }
            Ok(Some(mark)) => Err(StateWriteError::Moved(format!(
                "the commit reported {why}, and the mark is at generation {} revision {} with another change",
                mark.generation, mark.revision
            ))),
            Ok(None) => Err(StateWriteError::Unknown(format!(
                "the commit reported {why}, and the store holds no state mark any more"
            ))),
            Err(e) => Err(StateWriteError::Unknown(format!(
                "the commit reported {why}, and the mark cannot be read again: {e}"
            ))),
        }
    }

    /// The body of `write_state_change`, inside its transaction: reads the mark and what the events need, compares the mark's
    /// generation and revision with the change's, writes everything in one query and reads every statement's error.
    async fn state_change_in(
        &self,
        tx: &surrealdb::method::Transaction<Db>,
        change: &StateChange,
    ) -> Result<StateChangeWritten, StateWriteError> {
        let fault = StateWriteError::Fault;
        let row_id =
            |kind: &str, id: &str| RecordId::new("crm_state_view_row", format!("{kind}/{id}"));
        let entity_id = |t: &str, id: &str| RecordId::new("crm_state_entity", format!("{t}/{id}"));
        let mut row_ids: Vec<Value> = change
            .put_rows
            .iter()
            .map(|r| Value::RecordId(row_id(&r.kind, &r.id)))
            .collect();
        row_ids.extend(
            change
                .remove_rows
                .iter()
                .map(|(k, id)| Value::RecordId(row_id(k, id))),
        );
        let entity_ids: Vec<Value> = change
            .remove_entities
            .iter()
            .map(|(t, id)| Value::RecordId(entity_id(t, id)))
            .collect();
        let mut vars = Object::new();
        vars.insert("rows", Value::Array(row_ids.clone().into()));
        vars.insert("entities", Value::Array(entity_ids.clone().into()));
        let read = tx
            .query(
                "SELECT VALUE data FROM crm_state_mark:current;\n\
                 SELECT VALUE seq FROM crm_state_seq:current;\n\
                 SELECT kind, row_id, ord, text FROM $rows;\n\
                 SELECT type_name, entity_id, doc FROM $entities;\n\
                 SELECT VALUE text FROM crm_state_control:current",
            )
            .bind(Value::Object(vars));
        let mut read = self.run(read).await.map_err(fault)?;
        let errors = read.take_errors();
        if !errors.is_empty() {
            return Err(classify_state_errors(errors.into_iter().collect(), false));
        }
        let mut take = |index: usize| -> Result<Vec<Value>, StateWriteError> {
            into_rows(read.take::<Value>(index).map_err(|e| fault(db_error(e)))?).map_err(fault)
        };
        let mark = match take(0)?.into_iter().next() {
            Some(Value::Object(data)) => {
                let serde_json::Value::Object(map) = Value::Object(data).into_json_value() else {
                    return Err(fault(StoreError::Unavailable(
                        "the state mark is not an object".into(),
                    )));
                };
                StateMark::from_data(&map).map_err(|e| fault(StoreError::Unavailable(e)))?
            }
            _ => {
                return Err(fault(StoreError::Unavailable(
                    "the store holds no workspace state (no state mark)".into(),
                )))
            }
        };
        let seq = take(1)?
            .into_iter()
            .next()
            .map(|v| as_u64(&v, "crm_state_seq.seq"))
            .transpose()
            .map_err(fault)?
            .unwrap_or(0);
        let mut old_rows: HashMap<(String, String), (u64, String)> = HashMap::new();
        for row in take(2)? {
            let Value::Object(row) = row else {
                return Err(fault(StoreError::Unavailable(
                    "a state view row is not an object".into(),
                )));
            };
            let ord = row.get("ord").ok_or_else(|| {
                fault(StoreError::Unavailable(
                    "a state view row has no `ord`".into(),
                ))
            })?;
            old_rows.insert(
                (
                    get_string(&row, "kind").map_err(fault)?,
                    get_string(&row, "row_id").map_err(fault)?,
                ),
                (
                    as_u64(ord, "crm_state_view_row.ord").map_err(fault)?,
                    get_string(&row, "text").map_err(fault)?,
                ),
            );
        }
        let mut old_entities: HashMap<(String, String), String> = HashMap::new();
        for row in take(3)? {
            let Value::Object(row) = row else {
                return Err(fault(StoreError::Unavailable(
                    "a state entity is not an object".into(),
                )));
            };
            old_entities.insert(
                (
                    get_string(&row, "type_name").map_err(fault)?,
                    get_string(&row, "entity_id").map_err(fault)?,
                ),
                get_string(&row, "doc").map_err(fault)?,
            );
        }
        let old_control = match take(4)?.into_iter().next() {
            Some(Value::String(text)) => Some(text),
            Some(_) => {
                return Err(fault(StoreError::Unavailable(
                    "the state control text is not text".into(),
                )))
            }
            None => None,
        };

        // The compare: the generation and the revision together (the revision restarts with every import).
        if mark.format != crm_state::viewstate::STATE_FORMAT {
            return Err(fault(StoreError::Unavailable(format!(
                "the stored state is of format {}, this store writes format {}",
                mark.format,
                crm_state::viewstate::STATE_FORMAT
            ))));
        }
        if mark.generation != change.expect_generation || mark.revision != change.expect_revision {
            return Err(StateWriteError::Moved(format!(
                "the change was made against generation {} revision {}, the store holds generation {} revision {}",
                change.expect_generation, change.expect_revision, mark.generation, mark.revision
            )));
        }
        if let Some(s) = &mark.stale {
            return Err(fault(StoreError::Unavailable(format!(
                "the stored workspace state is marked stale since {}: it is not written to",
                s.at
            ))));
        }

        // The events: one per view row put or removed, one per entity removed, and the control.
        let batch = Uuid::new_v4().to_string();
        let joined = |ord: u64, text: &str| format!("{ord}\n{text}");
        let mut events: Vec<Value> = Vec::new();
        let mut seq_now = seq;
        let mut event = |kind: &str,
                         what: &str,
                         name: String,
                         before: Option<String>,
                         after: Option<String>| {
            seq_now += 1;
            let mut row = Object::new();
            row.insert(
                "id",
                Value::RecordId(RecordId::new("crm_state_event", format!("{seq_now:020}"))),
            );
            row.insert("seq", seq_now as i64);
            row.insert("batch", batch.clone());
            row.insert("kind", kind);
            row.insert("what", what);
            row.insert("name", name);
            row.insert("before", before.map_or(Value::Null, Value::String));
            row.insert("after", after.map_or(Value::Null, Value::String));
            row.insert("at", change.at.clone());
            events.push(Value::Object(row));
        };
        let mut gone: Vec<Value> = Vec::new();
        let mut insert_rows: Vec<Value> = Vec::new();
        for r in &change.put_rows {
            let before = old_rows
                .get(&(r.kind.clone(), r.id.clone()))
                .map(|(o, t)| joined(*o, t));
            let record = row_id(&r.kind, &r.id);
            gone.push(Value::RecordId(record.clone()));
            let mut row = Object::new();
            row.insert("id", Value::RecordId(record));
            row.insert("kind", r.kind.clone());
            row.insert("row_id", r.id.clone());
            row.insert("ord", r.ord as i64);
            row.insert("text", r.text.clone());
            insert_rows.push(Value::Object(row));
            event(
                if before.is_some() {
                    "updated"
                } else {
                    "created"
                },
                "view_row",
                format!("{}/{}", r.kind, r.id),
                before,
                Some(joined(r.ord, &r.text)),
            );
        }
        for (kind, id) in &change.remove_rows {
            let Some((ord, text)) = old_rows.get(&(kind.clone(), id.clone())) else {
                return Err(fault(StoreError::Invalid(format!(
                    "the view row {kind}/{id} to remove is not stored"
                ))));
            };
            gone.push(Value::RecordId(row_id(kind, id)));
            event(
                "destroyed",
                "view_row",
                format!("{kind}/{id}"),
                Some(joined(*ord, text)),
                None,
            );
        }
        for (t, id) in &change.remove_entities {
            let Some(doc) = old_entities.get(&(t.clone(), id.clone())) else {
                return Err(fault(StoreError::Invalid(format!(
                    "the entity {t}/{id} to remove is not stored"
                ))));
            };
            gone.push(Value::RecordId(entity_id(t, id)));
            event(
                "destroyed",
                "entity",
                format!("{t}/{id}"),
                Some(doc.clone()),
                None,
            );
        }
        let control = crate::state::control_text(&change.hashes, &change.control);
        event(
            if old_control.is_some() {
                "updated"
            } else {
                "created"
            },
            "control",
            "control".into(),
            old_control,
            Some(control.clone()),
        );
        let (first_seq, last_seq) = (seq + 1, seq_now);

        let mut statements: Vec<&str> = Vec::new();
        let mut vars = Object::new();
        if !gone.is_empty() {
            statements.push("DELETE $gone RETURN NONE");
            vars.insert("gone", Value::Array(gone.into()));
        }
        if !insert_rows.is_empty() {
            statements.push("INSERT INTO crm_state_view_row $view_rows RETURN NONE");
            vars.insert("view_rows", Value::Array(insert_rows.into()));
        }
        statements.push("UPSERT crm_state_control:current SET text = $control RETURN NONE");
        vars.insert("control", control);
        statements.push("INSERT INTO crm_state_event $events RETURN NONE");
        vars.insert("events", Value::Array(events.into()));
        statements.push("UPSERT crm_state_seq:current SET seq = $seq RETURN NONE");
        vars.insert("seq", last_seq as i64);
        statements.push(
            "UPDATE crm_state_mark:current SET data.revision = $revision, data.view_rows = $count, data.entities = $entities, data.change = $change RETURN NONE",
        );
        vars.insert("change", change.id.clone());
        vars.insert("revision", change.control.revision as i64);
        vars.insert("count", change.view_rows as i64);
        vars.insert(
            "entities",
            mark.entities
                .saturating_sub(change.remove_entities.len() as u64) as i64,
        );
        let writes = tx.query(statements.join(";\n")).bind(Value::Object(vars));
        let mut written = self.run(writes).await.map_err(fault)?;
        let errors = written.take_errors();
        if !errors.is_empty() {
            return Err(classify_state_errors(errors.into_iter().collect(), false));
        }
        Ok(StateChangeWritten {
            revision: change.control.revision,
            first_seq,
            last_seq,
        })
    }

    /// Runs definition statements and checks every one of them.
    async fn run_checked<C>(&self, query: surrealdb::method::Query<'_, C>) -> Result<(), StoreError>
    where
        C: surrealdb::Connection,
    {
        let mut defined = query.await.map_err(db_error)?;
        for index in 0..defined.num_statements() {
            defined
                .take::<Value>(index)
                .map_err(|e| StoreError::Unavailable(format!("definition {index} refused: {e}")))?;
        }
        Ok(())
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

        // 1. Define the tables this batch addresses that are not known to
        //    exist, inside the transaction: a definition takes part in it
        //    (shown by `a_definition_takes_part_in_the_transaction`), so a
        //    batch that fails leaves no table behind. The table names are
        //    bound values; the text is fixed.
        let mut tables: Vec<String> = Vec::new();
        for change in &batch.changes {
            let table = change.key().table();
            if !tables.contains(&table) {
                tables.push(table);
            }
        }
        let unknown: Vec<String> = tables
            .iter()
            .filter(|t| !self.is_known(t))
            .cloned()
            .collect();
        if !unknown.is_empty() {
            let define = tx.query(OBJECT_TABLES).bind((
                "tables",
                Value::Array(unknown.iter().cloned().map(Value::String).collect()),
            ));
            if let Err(e) = self.run_checked(define).await {
                return abandon(tx, e).await;
            }
        }

        // 2. Read the current sequence and every addressed row, inside the
        //    transaction.
        let ids: Vec<Value> = batch
            .changes
            .iter()
            .map(|c| Value::RecordId(record_id(c.key())))
            .collect();
        let read = tx
            .query("SELECT VALUE seq FROM crm_meta:store")
            .query(
                "SELECT record::tb(id) AS tb, record::id(id) AS id, rev, workspace, data \
                 FROM $ids",
            )
            .bind(("ids", Value::Array(ids.clone().into())));
        let stored = match self.run(read).await {
            Ok(mut read) => stored_state(&mut read),
            Err(e) => Err(e),
        };
        let (last_seq_before, rows) = match stored {
            Ok(s) => s,
            Err(e) => return abandon(tx, e).await,
        };

        // 3. A Replace or Remove of a row that belongs to another workspace
        //    than its key names is refused as invalid, not reported as a
        //    conflict: an object's id belongs to one workspace, so a
        //    mismatch is a caller's bug or an attack.
        for (index, change) in batch.changes.iter().enumerate() {
            if let Change::Replace { key, .. } | Change::Remove { key, .. } = change {
                if let Some(row) = rows.get(&row_key(key)) {
                    if row.workspace != key.workspace.to_string() {
                        let refusal = StoreError::Invalid(format!(
                            "change {index}: the row {} of {} belongs to another workspace \
                             than the key's",
                            key.record_id(),
                            key.table()
                        ));
                        return abandon(tx, refusal).await;
                    }
                }
            }
        }

        // 4. Check every change against the rows just read; collect every
        //    failure, not only the first.
        let mut conflicts = Vec::new();
        for (index, change) in batch.changes.iter().enumerate() {
            let found = rows.get(&row_key(change.key())).map(|row| row.rev);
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

        // 5. Write every row, one event per change, and the new sequence -
        //    one set-based statement per kind of write (a statement costs a
        //    fixed overhead in this engine, see the observations file; the
        //    creates are grouped per table, one `INSERT` for each), then
        //    read back what the transaction now holds and compare it with
        //    what was meant. The statement text is fixed; every value,
        //    table names included, is a binding.
        let batch_id = Uuid::new_v4().to_string();
        let first_seq = last_seq_before + 1;
        let last_seq = last_seq_before + batch.changes.len() as u64;
        let actor = batch.actor.clone().into_value();
        let mut creates: BTreeMap<String, Vec<Value>> = BTreeMap::new();
        let mut replaces = Vec::new();
        let mut removes = Vec::new();
        let mut events = Vec::with_capacity(batch.changes.len());
        let mut event_ids = Vec::with_capacity(batch.changes.len());
        let mut revisions = Vec::with_capacity(batch.changes.len());
        for (index, change) in batch.changes.iter().enumerate() {
            let key = change.key();
            let seq = first_seq + index as u64;
            let before = rows.get(&row_key(key)).map(|row| row.data.clone());
            let (kind, after, rev) = match change {
                Change::Create { key, data } => {
                    let Value::Object(mut row) = row_content(key, data, 1) else {
                        unreachable!("row_content builds an object")
                    };
                    row.insert("id", Value::RecordId(record_id(key)));
                    creates
                        .entry(key.table())
                        .or_default()
                        .push(Value::Object(row));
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
            statements.push(
                "FOR $g IN $creates { LET $tb = $g.t; INSERT INTO $tb $g.rows RETURN NONE; }",
            );
            let groups: Vec<Value> = creates
                .into_iter()
                .map(|(table, rows)| {
                    let mut group = Object::new();
                    group.insert("t", table);
                    group.insert("rows", Value::Array(rows.into()));
                    Value::Object(group)
                })
                .collect();
            vars.insert("creates", Value::Array(groups.into()));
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
        statements.push("SELECT record::tb(id) AS tb, record::id(id) AS id, rev FROM $ids");
        statements.push("SELECT seq, batch FROM $event_ids");
        statements.push("SELECT VALUE seq FROM crm_meta:store");
        vars.insert("events", Value::Array(events.into()));
        vars.insert("seq", last_seq as i64);
        vars.insert("ids", Value::Array(ids.into()));
        vars.insert("event_ids", Value::Array(event_ids.into()));
        let writes = tx.query(statements.join(";\n")).bind(Value::Object(vars));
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
        // Only now are the tables certain to exist.
        self.remember(unknown);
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

    async fn ensure_object(&self, _workspace: Uuid, object: Uuid) -> Result<(), StoreError> {
        let table = table_of(object);
        if self.is_known(&table) {
            return Ok(());
        }
        // One definition at a time with `apply`, whose transaction defines
        // tables too.
        let _serial = self.apply_lock.lock().await;
        let define = self.db.query(OBJECT_TABLES).bind((
            "tables",
            Value::Array(vec![Value::String(table.clone())].into()),
        ));
        self.run_checked(define).await?;
        self.remember([table]);
        Ok(())
    }

    async fn ensure_index(&self, object: Uuid, spec: &IndexSpec) -> Result<IndexState, StoreError> {
        // Before anything is sent: the paths are the one text written into a
        // statement.
        index::validate(spec)?;
        let table = table_of(object);
        // `DEFINE INDEX` on a table that does not exist would define the
        // table, without its fields: the table is defined by `ensure_object`
        // or by a write, not here.
        if !self.table_defined(&table).await? {
            return Err(StoreError::Invalid(format!(
                "object {object} has no table; call ensure_object first"
            )));
        }
        let name = index::name_of(spec);
        // The columns are the only formatted text, and passed `validate`;
        // the table, the index name and its comment are bindings. The engine
        // builds the index in the background (`CONCURRENTLY`): the statement
        // returns at once and writes go on.
        let define = format!(
            "DEFINE INDEX IF NOT EXISTS $n ON $t FIELDS {} COMMENT $c CONCURRENTLY",
            index::columns(spec)
        );
        {
            let _serial = self.apply_lock.lock().await;
            let query = self
                .db
                .query(define)
                .bind(("n", name.clone()))
                .bind(("t", table.clone()))
                .bind(("c", index::comment_of(spec)));
            self.run_checked(query).await?;
        }
        // What the database has under that name, not what was asked for: an
        // index of that name that is not this one is not ours to report.
        self.table_indexes(&table)
            .await?
            .into_iter()
            .find(|(found, _)| index::name_of(found) == name)
            .map(|(_, state)| state)
            .ok_or_else(|| {
                StoreError::Unavailable(format!(
                    "index {name} exists on {table} with another definition"
                ))
            })
    }

    async fn indexes(&self, object: Uuid) -> Result<Vec<(IndexSpec, IndexState)>, StoreError> {
        self.table_indexes(&table_of(object)).await
    }

    async fn set_import_mark(&self, mark: &ImportMark) -> Result<(), StoreError> {
        let data = serde_json::Value::Object(mark.to_data()).into_value();
        let _serial = self.apply_lock.lock().await;
        let write = self
            .db
            .query("UPSERT crm_import_mark:current SET data = $data RETURN NONE")
            .bind(("data", data));
        self.run_checked(write).await
    }

    async fn set_seed_record(&self, record: &SeedRecord) -> Result<(), StoreError> {
        let data = serde_json::Value::Object(record.to_data()).into_value();
        let _serial = self.apply_lock.lock().await;
        let write = self
            .db
            .query("UPSERT crm_seed:current SET data = $data RETURN NONE")
            .bind(("data", data));
        self.run_checked(write).await
    }

    async fn replace_state(&self, import: StateImport) -> Result<StateWritten, StoreError> {
        if import.format != crm_state::viewstate::STATE_FORMAT {
            return Err(StoreError::Invalid(format!(
                "the import is of state format {}, this store writes format {}",
                import.format,
                crm_state::viewstate::STATE_FORMAT
            )));
        }
        // One at a time with `apply` and the other writes: the state events have a sequence of
        // their own, read and written inside the transaction.
        let _serial = self.apply_lock.lock().await;
        let tx = self.db.clone().begin().await.map_err(db_error)?;
        let read = tx
            .query("SELECT type_name, entity_id, doc FROM crm_state_entity")
            .query("SELECT field, args, top FROM crm_state_root")
            .query("SELECT VALUE seq FROM crm_state_seq:current")
            .query("SELECT kind, row_id, ord, text FROM crm_state_view_row")
            .query("SELECT VALUE text FROM crm_state_control:current");
        let stored = match self.run(read).await {
            Ok(mut read) => stored_state_rows(&mut read),
            Err(e) => Err(e),
        };
        let old = match stored {
            Ok(s) => s,
            Err(e) => return abandon(tx, e).await,
        };
        let plan = match plan_state(&import, &old) {
            Ok(plan) => plan,
            Err(e) => return abandon(tx, e).await,
        };
        let mut statements: Vec<&str> = Vec::new();
        let mut vars = Object::new();
        if !plan.gone.is_empty() {
            statements.push("DELETE $gone RETURN NONE");
            vars.insert("gone", Value::Array(plan.gone.into()));
        }
        if !plan.entity_rows.is_empty() {
            statements.push("INSERT INTO crm_state_entity $entity_rows RETURN NONE");
            vars.insert("entity_rows", Value::Array(plan.entity_rows.into()));
        }
        if !plan.root_rows.is_empty() {
            statements.push("INSERT INTO crm_state_root $root_rows RETURN NONE");
            vars.insert("root_rows", Value::Array(plan.root_rows.into()));
        }
        if !plan.view_rows.is_empty() {
            statements.push("INSERT INTO crm_state_view_row $view_rows RETURN NONE");
            vars.insert("view_rows", Value::Array(plan.view_rows.into()));
        }
        if let Some(text) = plan.control {
            statements.push("UPSERT crm_state_control:current SET text = $control RETURN NONE");
            vars.insert("control", text);
        }
        if !plan.events.is_empty() {
            statements.push("INSERT INTO crm_state_event $events RETURN NONE");
            statements.push("UPSERT crm_state_seq:current SET seq = $seq RETURN NONE");
            vars.insert("events", Value::Array(plan.events.into()));
            vars.insert("seq", plan.written.last_seq as i64);
        }
        statements.push("DELETE crm_state_locale RETURN NONE");
        if !import.locales.is_empty() {
            statements.push("INSERT INTO crm_state_locale $locale_rows RETURN NONE");
            let rows: Vec<Value> = import
                .locales
                .iter()
                .map(|(locale, text)| {
                    let mut row = Object::new();
                    row.insert(
                        "id",
                        Value::RecordId(RecordId::new("crm_state_locale", locale.clone())),
                    );
                    row.insert("locale", locale.clone());
                    row.insert("text", text.clone());
                    Value::Object(row)
                })
                .collect();
            vars.insert("locale_rows", Value::Array(rows.into()));
        }
        let mark = StateMark {
            locales: import.locales.iter().map(|(l, _)| l.clone()).collect(),
            format: import.format,
            revision: import.control.revision,
            view_rows: import.view_rows.len() as u64,
            generation: Uuid::new_v4().to_string(),
            reference: import.reference.clone(),
            source: import.source.clone(),
            at: import.at.clone(),
            entities: import.entities.len() as u64,
            roots: import.roots.len() as u64,
            left_out: import.left_out.clone(),
            stale: None,
            change: None,
        };
        statements.push("UPSERT crm_state_mark:current SET data = $mark RETURN NONE");
        vars.insert(
            "mark",
            serde_json::Value::Object(mark.to_data()).into_value(),
        );
        let writes = tx.query(statements.join(";\n")).bind(Value::Object(vars));
        match self.run(writes).await {
            Ok(mut written) => {
                for index in 0..statements.len() {
                    if let Err(e) = written.take::<Value>(index) {
                        return abandon(tx, db_error(e)).await;
                    }
                }
            }
            Err(e) => return abandon(tx, e).await,
        }
        tx.commit().await.map_err(db_error)?;
        Ok(plan.written)
    }

    async fn write_state_change(
        &self,
        change: StateChange,
    ) -> Result<StateChangeWritten, StateWriteError> {
        check_state_change(&change).map_err(StateWriteError::Fault)?;
        // One at a time with `apply`, `replace_state` and the other writes: the state events have a sequence of their own,
        // read and written inside the transaction.
        let _serial = self.apply_lock.lock().await;
        let tx = self
            .db
            .clone()
            .begin()
            .await
            .map_err(|e| StateWriteError::Fault(db_error(e)))?;
        let injected = self
            .commit_fault
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take();
        match self.state_change_in(&tx, &change).await {
            Ok(written) => match self.commit_state(tx, injected).await {
                Ok(()) => Ok(written),
                // whatever the commit's error - a conflict included: it is only what the commit said - the mark decides
                Err(e) => {
                    let said = classify_state_errors(vec![(0, e)], true);
                    self.reconcile(&change, written, &said, injected).await
                }
            },
            Err(e) => {
                if let Err(c) = tx.cancel().await {
                    tracing::warn!("cancelling an abandoned state transaction failed: {c}");
                }
                Err(e)
            }
        }
    }

    async fn mark_state_stale(&self, at: &str, reason: &str) -> Result<(), StoreError> {
        let stale = serde_json::json!({ "at": at, "reason": reason }).into_value();
        let _serial = self.apply_lock.lock().await;
        let write = self
            .db
            .query("UPDATE crm_state_mark:current SET data.stale = $stale RETURN NONE")
            .bind(("stale", stale));
        self.run_checked(write).await
    }

    fn origin(&self) -> &str {
        &self.origin
    }
}

/// What `replace_state` writes: the rows to delete (gone or changed) and to insert, the events,
/// and the counts.
struct StatePlan {
    gone: Vec<Value>,
    entity_rows: Vec<Value>,
    root_rows: Vec<Value>,
    view_rows: Vec<Value>,
    /// The text of the control row, when it is new or changed.
    control: Option<Value>,
    events: Vec<Value>,
    written: StateWritten,
}

type StateTexts = HashMap<(String, String), String>;

/// What the store holds of the state before a replacement.
struct StoredNow {
    entities: StateTexts,
    roots: StateTexts,
    /// (kind, id) -> (ord, text).
    view_rows: HashMap<(String, String), (u64, String)>,
    control: Option<String>,
    seq: u64,
}

/// The first query of `replace_state`: the rows now stored and the last event sequence.
fn stored_state_rows(read: &mut surrealdb::IndexedResults) -> Result<StoredNow, StoreError> {
    let mut texts = |index: usize, names: [&str; 3]| -> Result<StateTexts, StoreError> {
        let mut out = HashMap::new();
        for row in into_rows(read.take::<Value>(index).map_err(db_error)?)? {
            let Value::Object(row) = row else {
                return Err(StoreError::Unavailable(
                    "a state row is not an object".into(),
                ));
            };
            out.insert(
                (get_string(&row, names[0])?, get_string(&row, names[1])?),
                get_string(&row, names[2])?,
            );
        }
        Ok(out)
    };
    let entities = texts(0, ["type_name", "entity_id", "doc"])?;
    let roots = texts(1, ["field", "args", "top"])?;
    let seq = into_rows(read.take::<Value>(2).map_err(db_error)?)?
        .into_iter()
        .next()
        .map(|v| as_u64(&v, "crm_state_seq.seq"))
        .transpose()?
        .unwrap_or(0);
    let mut view_rows = HashMap::new();
    for row in into_rows(read.take::<Value>(3).map_err(db_error)?)? {
        let Value::Object(row) = row else {
            return Err(StoreError::Unavailable(
                "a state view row is not an object".into(),
            ));
        };
        view_rows.insert(
            (get_string(&row, "kind")?, get_string(&row, "row_id")?),
            (
                as_u64(
                    row.get("ord").ok_or_else(|| {
                        StoreError::Unavailable("a state view row has no `ord`".into())
                    })?,
                    "crm_state_view_row.ord",
                )?,
                get_string(&row, "text")?,
            ),
        );
    }
    let control = match into_rows(read.take::<Value>(4).map_err(db_error)?)?
        .into_iter()
        .next()
    {
        Some(Value::String(text)) => Some(text),
        Some(_) => {
            return Err(StoreError::Unavailable(
                "the state control text is not text".into(),
            ))
        }
        None => None,
    };
    Ok(StoredNow {
        entities,
        roots,
        view_rows,
        control,
        seq,
    })
}

/// The diff between the stored state and the import: what to delete, what to insert, and one
/// event per row that is new, changed or gone.
fn plan_state(import: &StateImport, now: &StoredNow) -> Result<StatePlan, StoreError> {
    let (old_entities, old_roots) = (&now.entities, &now.roots);
    let batch = Uuid::new_v4().to_string();
    let mut plan = StatePlan {
        gone: Vec::new(),
        entity_rows: Vec::new(),
        root_rows: Vec::new(),
        view_rows: Vec::new(),
        control: None,
        events: Vec::new(),
        written: StateWritten::default(),
    };
    let mut seq = now.seq;
    let mut event = |plan: &mut StatePlan,
                     kind: &str,
                     what: &str,
                     name: String,
                     before: Option<&String>,
                     after: Option<&String>| {
        seq += 1;
        let id = RecordId::new("crm_state_event", format!("{seq:020}"));
        let mut row = Object::new();
        row.insert("id", Value::RecordId(id));
        row.insert("seq", seq as i64);
        row.insert("batch", batch.clone());
        row.insert("kind", kind);
        row.insert("what", what);
        row.insert("name", name);
        row.insert(
            "before",
            before.map_or(Value::Null, |t| Value::String(t.clone())),
        );
        row.insert(
            "after",
            after.map_or(Value::Null, |t| Value::String(t.clone())),
        );
        row.insert("at", import.at.clone());
        plan.events.push(Value::Object(row));
        if plan.written.first_seq == 0 {
            plan.written.first_seq = seq;
        }
        plan.written.last_seq = seq;
    };
    let mut seen: HashSet<(&str, &str, &str)> = HashSet::new();
    for (t, id, doc) in &import.entities {
        if !seen.insert(("entity", t, id)) {
            return Err(StoreError::Invalid(format!(
                "the entity {t}:{id} is in the import twice"
            )));
        }
        let record = RecordId::new("crm_state_entity", format!("{t}/{id}"));
        match old_entities.get(&(t.clone(), id.clone())) {
            Some(old) if old == doc => plan.written.unchanged += 1,
            old => {
                let kind = if old.is_some() {
                    plan.gone.push(Value::RecordId(record.clone()));
                    plan.written.updated += 1;
                    "updated"
                } else {
                    plan.written.created += 1;
                    "created"
                };
                let mut row = Object::new();
                row.insert("id", Value::RecordId(record));
                row.insert("type_name", t.clone());
                row.insert("entity_id", id.clone());
                row.insert("doc", doc.clone());
                plan.entity_rows.push(Value::Object(row));
                event(
                    &mut plan,
                    kind,
                    "entity",
                    format!("{t}/{id}"),
                    old,
                    Some(doc),
                );
            }
        }
    }
    for (f, a, top) in &import.roots {
        if !seen.insert(("root", f, a)) {
            return Err(StoreError::Invalid(format!(
                "the root {f}({a}) is in the import twice"
            )));
        }
        let record = RecordId::new("crm_state_root", format!("{f}/{a}"));
        match old_roots.get(&(f.clone(), a.clone())) {
            Some(old) if old == top => plan.written.unchanged += 1,
            old => {
                let kind = if old.is_some() {
                    plan.gone.push(Value::RecordId(record.clone()));
                    plan.written.updated += 1;
                    "updated"
                } else {
                    plan.written.created += 1;
                    "created"
                };
                let mut row = Object::new();
                row.insert("id", Value::RecordId(record));
                row.insert("field", f.clone());
                row.insert("args", a.clone());
                row.insert("top", top.clone());
                plan.root_rows.push(Value::Object(row));
                event(&mut plan, kind, "root", format!("{f}({a})"), old, Some(top));
            }
        }
    }
    let mut removed: Vec<(&(String, String), &String)> = old_entities
        .iter()
        .filter(|(k, _)| !seen.contains(&("entity", k.0.as_str(), k.1.as_str())))
        .collect();
    removed.sort();
    for ((t, id), old) in removed {
        plan.gone.push(Value::RecordId(RecordId::new(
            "crm_state_entity",
            format!("{t}/{id}"),
        )));
        plan.written.removed += 1;
        event(
            &mut plan,
            "destroyed",
            "entity",
            format!("{t}/{id}"),
            Some(old),
            None,
        );
    }
    let mut removed: Vec<(&(String, String), &String)> = old_roots
        .iter()
        .filter(|(k, _)| !seen.contains(&("root", k.0.as_str(), k.1.as_str())))
        .collect();
    removed.sort();
    for ((f, a), old) in removed {
        plan.gone.push(Value::RecordId(RecordId::new(
            "crm_state_root",
            format!("{f}/{a}"),
        )));
        plan.written.removed += 1;
        event(
            &mut plan,
            "destroyed",
            "root",
            format!("{f}({a})"),
            Some(old),
            None,
        );
    }
    // The view rows (format 2): the row's place and its text are one thing; the event carries `ord` and the text.
    let joined = |ord: u64, text: &str| format!("{ord}\n{text}");
    let mut seen_rows: HashSet<(&str, &str)> = HashSet::new();
    for r in &import.view_rows {
        if !seen_rows.insert((r.kind.as_str(), r.id.as_str())) {
            return Err(StoreError::Invalid(format!(
                "the view row {}:{} is in the import twice",
                r.kind, r.id
            )));
        }
        let record = RecordId::new("crm_state_view_row", format!("{}/{}", r.kind, r.id));
        let after = joined(r.ord, &r.text);
        let key = (r.kind.clone(), r.id.clone());
        let before = now.view_rows.get(&key).map(|(o, t)| joined(*o, t));
        match &before {
            Some(b) if *b == after => plan.written.unchanged += 1,
            old => {
                let kind = if old.is_some() {
                    plan.gone.push(Value::RecordId(record.clone()));
                    plan.written.updated += 1;
                    "updated"
                } else {
                    plan.written.created += 1;
                    "created"
                };
                let mut row = Object::new();
                row.insert("id", Value::RecordId(record));
                row.insert("kind", r.kind.clone());
                row.insert("row_id", r.id.clone());
                row.insert("ord", r.ord as i64);
                row.insert("text", r.text.clone());
                plan.view_rows.push(Value::Object(row));
                event(
                    &mut plan,
                    kind,
                    "view_row",
                    format!("{}/{}", r.kind, r.id),
                    old.as_ref(),
                    Some(&after),
                );
            }
        }
    }
    let mut removed: Vec<(&(String, String), String)> = now
        .view_rows
        .iter()
        .filter(|(k, _)| !seen_rows.contains(&(k.0.as_str(), k.1.as_str())))
        .map(|(k, (o, t))| (k, joined(*o, t)))
        .collect();
    removed.sort();
    for ((k, id), old) in removed {
        plan.gone.push(Value::RecordId(RecordId::new(
            "crm_state_view_row",
            format!("{k}/{id}"),
        )));
        plan.written.removed += 1;
        event(
            &mut plan,
            "destroyed",
            "view_row",
            format!("{k}/{id}"),
            Some(&old),
            None,
        );
    }
    // The control row: the hash tokens and the rest of what a write needs.
    let control = crate::state::control_text(&import.hashes, &import.control);
    match &now.control {
        Some(old) if *old == control => plan.written.unchanged += 1,
        old => {
            if old.is_some() {
                plan.written.updated += 1;
            } else {
                plan.written.created += 1;
            }
            event(
                &mut plan,
                if old.is_some() { "updated" } else { "created" },
                "control",
                "control".into(),
                old.as_ref(),
                Some(&control),
            );
            plan.control = Some(Value::String(control));
        }
    }
    Ok(plan)
}

/// What a failed transaction of a state change was: the per-statement errors the SDK reports (its `.await` never returns
/// `Err` for them, and `check()` gives statement 1's "not executed due to a failed transaction", never the cause), or the
/// error of the commit. A `TransactionConflict` ("this transaction can be retried") is "the state moved": the caller reads
/// again and applies its rule again. Anything else is a fault, to be refused and never retried as if it were that.
///
/// A conflict is told from the SDK's typed error; from its message ("This transaction can be retried") **only for the commit**
/// (`commit`), where the SDK may give the text alone (WP-064 stage 3, part C).
fn classify_state_errors(
    mut errors: Vec<(usize, surrealdb::Error)>,
    commit: bool,
) -> StateWriteError {
    errors.sort_by_key(|(index, _)| *index);
    // the statements after the failed one are answered "not executed": they say nothing of the cause
    let causes: Vec<&(usize, surrealdb::Error)> = errors
        .iter()
        .filter(|(_, e)| !matches!(e.query_details(), Some(QueryError::NotExecuted)))
        .collect();
    let conflict = |e: &surrealdb::Error| {
        matches!(e.query_details(), Some(QueryError::TransactionConflict))
            || (commit && e.to_string().contains("This transaction can be retried"))
    };
    if let Some((_, e)) = causes.iter().find(|(_, e)| conflict(e)) {
        return StateWriteError::Moved(format!("a transaction conflict: {e}"));
    }
    match causes.first() {
        Some((_, e)) if is_timeout(e) => StateWriteError::Fault(StoreError::Timeout),
        Some((index, e)) => StateWriteError::Fault(StoreError::Statement {
            index: *index,
            message: e.to_string(),
        }),
        None => StateWriteError::Fault(StoreError::Unavailable(
            "the state transaction failed and no statement says why".into(),
        )),
    }
}

/// The checks of a [`StateChange`] that need no database.
fn check_state_change(change: &StateChange) -> Result<(), StoreError> {
    const KINDS: [&str; 7] = [
        "view",
        "viewField",
        "viewFilter",
        "viewFilterGroup",
        "viewSort",
        "viewGroup",
        "navigationMenuItem",
    ];
    let bad = |what: String| Err(StoreError::Invalid(what));
    if change.id.is_empty() || change.id.len() > 128 {
        return bad("a state change needs an id of 1 to 128 characters".into());
    }
    if change.control.revision != change.expect_revision.saturating_add(1) {
        return bad(format!(
            "the change makes revision {} against revision {}: it must be one more",
            change.control.revision, change.expect_revision
        ));
    }
    if !valid_instant(&change.at) {
        return bad(format!("`at` is not an instant: {:?}", change.at));
    }
    let mut seen: HashSet<(&str, &str)> = HashSet::new();
    for r in &change.put_rows {
        if !KINDS.contains(&r.kind.as_str()) || r.id.is_empty() {
            return bad(format!("not a view row: {}/{}", r.kind, r.id));
        }
        if !seen.insert((r.kind.as_str(), r.id.as_str())) {
            return bad(format!("the view row {}/{} is put twice", r.kind, r.id));
        }
    }
    for (kind, id) in &change.remove_rows {
        if !KINDS.contains(&kind.as_str()) || id.is_empty() {
            return bad(format!("not a view row: {kind}/{id}"));
        }
    }
    for (t, id) in &change.remove_entities {
        if t.is_empty() || id.is_empty() {
            return bad("an entity to remove has no type or id".into());
        }
    }
    Ok(())
}

/// Does `crm_meta:store` exist? A database without the table, or without the
/// row, is not a store of ours. Reads only.
async fn has_meta_row(db: &Surreal<Db>) -> bool {
    let Ok(mut answer) = db.query("SELECT origin FROM crm_meta:store").await else {
        return false;
    };
    matches!(answer.take::<Value>(0), Ok(Value::Array(rows)) if !rows.is_empty())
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

/// A row as `apply` found it.
struct StoredRow {
    rev: u64,
    workspace: String,
    data: Value,
}

/// A row's place in the database: its table and its id in it. The record id
/// alone does not say which row: two objects may hold the same UUID.
fn row_key(key: &RecordKey) -> (String, String) {
    (key.table(), key.record_id())
}

/// The table and id of a row read back with `record::tb(id) AS tb,
/// record::id(id) AS id`.
fn read_key(row: &Object) -> Result<(String, String), StoreError> {
    Ok((get_string(row, "tb")?, get_string(row, "id")?))
}

/// The first query of `apply`: the last `seq` given out, and every
/// addressed row that exists, by table and id, with its revision, workspace
/// and data.
#[allow(clippy::type_complexity)]
fn stored_state(
    read: &mut surrealdb::IndexedResults,
) -> Result<(u64, HashMap<(String, String), StoredRow>), StoreError> {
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
        let id = read_key(&row)?;
        let rev = as_u64(row.get("rev").unwrap_or(&Value::None), "row.rev")?;
        let workspace = get_string(&row, "workspace")?;
        let data = row.get("data").cloned().unwrap_or(Value::None);
        rows.insert(
            id,
            StoredRow {
                rev,
                workspace,
                data,
            },
        );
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
        let rev = as_u64(row.get("rev").unwrap_or(&Value::None), "row.rev")?;
        revs.insert(read_key(&row)?, rev);
    }
    for (index, (change, rev)) in changes.iter().zip(revisions).enumerate() {
        let found = revs.get(&row_key(change.key())).copied();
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
        // A row is its table and its id: the workspace is not part of its
        // address, so two keys that differ only in workspace are one row.
        if !seen.insert((change.key().object, change.key().id)) {
            return Err(StoreError::Invalid(format!(
                "change {index}: row {} of object {} occurs twice in the batch",
                change.key().record_id(),
                change.key().object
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
    RecordId::new(key.table(), key.record_id())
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

#[cfg(test)]
mod state_change_tests {
    use super::*;
    use crm_state::viewstate::{StoredControl, StoredViewRow, STATE_FORMAT};

    fn run<F>(body: F)
    where
        F: std::future::Future<Output = ()> + Send + 'static,
    {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .thread_stack_size(10 * 1024 * 1024)
            .enable_all()
            .build()
            .unwrap();
        runtime.block_on(async {
            if let Err(e) = tokio::spawn(body).await {
                std::panic::resume_unwind(e.into_panic());
            }
        });
    }

    #[test]
    fn a_conflict_is_a_move_and_everything_else_is_a_fault() {
        let conflict = surrealdb::Error::query(
            "This transaction can be retried".into(),
            QueryError::TransactionConflict,
        );
        let not_executed = surrealdb::Error::query(
            "The query was not executed due to a failed transaction".into(),
            QueryError::NotExecuted,
        );
        let thrown = surrealdb::Error::thrown("a field is not what it should be".into());
        // the SDK reports the cause on one statement and "not executed" on the others, in no order
        assert!(matches!(
            classify_state_errors(
                vec![(0, not_executed.clone()), (2, conflict.clone())],
                false
            ),
            StateWriteError::Moved(_)
        ));
        assert!(matches!(
            classify_state_errors(vec![(3, conflict.clone())], false),
            StateWriteError::Moved(_)
        ));
        match classify_state_errors(
            vec![
                (0, not_executed.clone()),
                (1, thrown.clone()),
                (2, not_executed.clone()),
            ],
            false,
        ) {
            StateWriteError::Fault(StoreError::Statement { index, message }) => {
                assert_eq!(index, 1);
                assert!(message.contains("not what it should be"), "{message}");
            }
            other => panic!("{other:?}"),
        }
        // a fault next to a conflict is still a move: the caller reads again and the fault, if it is real, comes back
        assert!(matches!(
            classify_state_errors(vec![(1, thrown), (2, conflict)], false),
            StateWriteError::Moved(_)
        ));
        // only "not executed": no cause is known, and that is a fault, never a move
        assert!(matches!(
            classify_state_errors(vec![(0, not_executed)], false),
            StateWriteError::Fault(StoreError::Unavailable(_))
        ));
        // the message alone is a conflict only at the commit; on a statement it is that statement's fault
        let text_only = surrealdb::Error::thrown("This transaction can be retried".into());
        assert!(matches!(
            classify_state_errors(vec![(1, text_only.clone())], false),
            StateWriteError::Fault(StoreError::Statement { .. })
        ));
        assert!(matches!(
            classify_state_errors(vec![(0, text_only)], true),
            StateWriteError::Moved(_)
        ));
    }

    fn import() -> StateImport {
        StateImport {
            format: STATE_FORMAT,
            entities: vec![],
            roots: vec![],
            view_rows: vec![StoredViewRow {
                kind: "view".into(),
                id: "v1".into(),
                ord: 0,
                text: r#"{"id":"v1"}"#.into(),
            }],
            hashes: vec![("view".into(), "t1".into())],
            control: StoredControl {
                revision: 0,
                next_ord: 1,
                custom_application_id: None,
                field_group_order: vec![],
                named: vec![],
            },
            reference: "Twenty v2.59.3".into(),
            source: "http://127.0.0.1:3411".into(),
            at: "2026-11-22T10:00:00.000000Z".into(),
            left_out: vec![],
            locales: vec![],
        }
    }

    fn change(generation: &str) -> StateChange {
        StateChange {
            id: "change-1".into(),
            expect_generation: generation.into(),
            expect_revision: 0,
            put_rows: vec![StoredViewRow {
                kind: "view".into(),
                id: "v1".into(),
                ord: 1,
                text: r#"{"id":"v1","name":"x"}"#.into(),
            }],
            remove_rows: vec![],
            remove_entities: vec![],
            hashes: vec![("view".into(), "t2".into())],
            control: StoredControl {
                revision: 1,
                next_ord: 2,
                custom_application_id: None,
                field_group_order: vec![],
                named: vec![],
            },
            view_rows: 1,
            at: "2026-11-22T11:00:00.000000Z".into(),
        }
    }

    /// A statement the database refuses in the middle of the transaction is a fault - not "moved" - and leaves nothing
    /// behind (the rows, the control, the events and the mark are as before); once the cause is gone the same change lands.
    #[test]
    fn a_statement_the_database_refuses_is_a_fault_and_changes_nothing() {
        run(async {
            let store = StandaloneStore::in_memory(Options::default())
                .await
                .unwrap();
            store.replace_state(import()).await.unwrap();
            let mark = crate::read_state_mark(&store).await.unwrap().unwrap();
            let before = crate::read_state(&store).await.unwrap();

            // the cause: an event of the table the rows go to refuses them, under the store
            store
                .db
                .query("DEFINE EVENT refuse ON TABLE crm_state_view_row WHEN $event = 'CREATE' THEN { THROW 'an event of the table refuses the row' }")
                .await
                .unwrap()
                .check()
                .unwrap();
            let error = store
                .write_state_change(change(&mark.generation))
                .await
                .unwrap_err();
            match &error {
                StateWriteError::Fault(StoreError::Statement { message, .. }) => {
                    assert!(!message.is_empty())
                }
                other => panic!("a fault, not a move: {other:?}"),
            }
            store
                .db
                .query("REMOVE EVENT refuse ON TABLE crm_state_view_row")
                .await
                .unwrap()
                .check()
                .unwrap();
            assert_eq!(
                crate::read_state(&store).await.unwrap(),
                before,
                "the transaction left nothing"
            );
            let events: Vec<Value> = store
                .db
                .query("SELECT VALUE seq FROM crm_state_event")
                .await
                .unwrap()
                .take::<Vec<Value>>(0)
                .unwrap();
            assert_eq!(
                events.len(),
                2,
                "only the import's two events (view row, control)"
            );

            let written = store
                .write_state_change(change(&mark.generation))
                .await
                .unwrap();
            assert_eq!(written.revision, 1);
        });
    }
}
