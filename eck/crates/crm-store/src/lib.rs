//! `crm-store`: the one door through which CRM records are read and written.
//!
//! Reads are statements written by the layer above ([`Store::read`]); writes
//! are never statements but lists of [`Change`]s that the store itself turns
//! into rows and events ([`Store::apply`]). Every change appends its event to
//! the durable log in the same transaction as the row (ARCHITECTURE D6), so
//! "every change is also an event" is a property of the store, not a habit of
//! its callers.
//!
//! [`StandaloneStore`] is the embedded implementation (ARCHITECTURE D10). The
//! implementation that hands writes to the WMS is a later package; it
//! implements the same trait.
//!
//! **Layout.** A record lives in a table of its object, `crm_r_<object id>`,
//! under its UUID ([`key`]); the rows of one object share nothing with the
//! rows of another, so an index of one object never carries another's rows
//! (ARCHITECTURE D2). A table must exist before it is read: a caller runs
//! [`Store::ensure_object`] for every object it knows when it starts, because
//! a `SELECT` from an object whose table was never defined is an error of that
//! statement, not an empty result. [`Store::apply`] defines the tables of the
//! changes it applies by itself, so the first write to a new object needs no
//! `ensure_object`, but a read before that first write does. Indexes are
//! defined on demand with [`Store::ensure_index`]; the store keeps no list of
//! them, it reads them back from the database.
//!
//! **Runtime requirement.** The embedded engine needs deep stacks: run the
//! store on a multi-threaded Tokio runtime whose worker threads have at least
//! 10 MiB of stack (`Builder::thread_stack_size`), as the SurrealDB SDK's own
//! documentation asks. On the 2 MiB threads of a plain `#[tokio::test]` a
//! debug build overflows its stack (`eck/docs/notes/surrealdb-4-observed.md`).

use async_trait::async_trait;
use crm_core::model_edit::Rule;
use uuid::Uuid;

pub mod auth;
mod index;
pub mod key;
pub mod mark;
pub mod model;
mod schema;
pub mod seed;
mod standalone;
pub mod state;

pub use auth::{
    normalise_email, AttemptKeys, AuthStore, IdentityImport, IdentityMark, IdentityWritten,
    ImportedUser, MembershipRecord, SessionBy,
};
pub use key::{object_source, table_of, KEY_PROJECTION};
pub use mark::{
    count_records, read_import_mark, ImportMark, MarkedObject, IMPORT_FORMAT,
    MIN_NATIVE_IMPORT_FORMAT,
};
pub use seed::{read_seed_record, SeedRecord};
pub use standalone::{is_held, wait_until_closed, CommitFault, Options, StandaloneStore};
pub use state::{
    control_from_text, control_text, read_model_row, read_state, read_state_locale,
    read_state_locales, read_state_mark, read_state_rows, read_workspace, StateChange,
    StateChangeWritten, StateImport, StateMark, StateStale, StateWriteError, StateWritten,
    StoredWorkspace,
};

/// Named parameters of a read statement.
pub type Bindings = serde_json::Map<String, serde_json::Value>;
/// A record as Twenty sees it.
pub type Data = serde_json::Map<String, serde_json::Value>;

/// The storage interface. Object-safe: the service holds an `Arc<dyn Store>`.
#[async_trait]
pub trait Store: Send + Sync {
    /// Run read statements. One JSON value per statement, in order.
    async fn read(
        &self,
        query: &str,
        bindings: Bindings,
    ) -> Result<Vec<serde_json::Value>, StoreError>;

    /// Apply every change, or none. One event per change, in the same transaction.
    async fn apply(&self, batch: WriteBatch) -> Result<Applied, StoreError>;

    /// Events of this store with `seq` greater than `after`, ascending, at most `limit`.
    async fn events_after(&self, after: u64, limit: usize) -> Result<Vec<Event>, StoreError>;

    /// Define the object's table if it is not defined. Idempotent, cheap when it exists.
    ///
    /// The table does not record `workspace`: an object's id belongs to one
    /// workspace, and every row carries it (see [`Store::apply`]).
    async fn ensure_object(&self, workspace: Uuid, object: Uuid) -> Result<(), StoreError>;

    /// Define an index over paths of `data` on the object's table, if not defined. Idempotent.
    ///
    /// The index is over `data.<path>` for each path, in the order given; the
    /// store neither adds nor reorders paths. A path is a list of segments,
    /// each an identifier (`[A-Za-z_][A-Za-z0-9_]{0,62}`); an empty list, an
    /// empty path, a segment of any other form, or more than eight paths is
    /// [`StoreError::Invalid`] and nothing is sent to the database. The
    /// object's table must be defined (`ensure_object`, or a first write),
    /// otherwise the call is `Invalid` too.
    ///
    /// The engine builds the index without blocking writes, so the call
    /// returns at once with [`IndexState::Building`] (or `Ready` when the
    /// build was already over). A query runs while an index builds, but does
    /// not use it until it is ready.
    async fn ensure_index(&self, object: Uuid, index: &IndexSpec)
        -> Result<IndexState, StoreError>;

    /// The indexes of the object's table that this store defined, as the
    /// database has them (an object with no table has none).
    async fn indexes(&self, object: Uuid) -> Result<Vec<(IndexSpec, IndexState)>, StoreError>;

    /// Write the import mark (see [`mark`]): the one record that says this
    /// store is the import of a workspace's definitions. Replaces any mark
    /// already there; makes no event. The default refuses: a store that
    /// cannot keep a mark cannot be served natively.
    async fn set_import_mark(&self, _mark: &ImportMark) -> Result<(), StoreError> {
        Err(StoreError::Unavailable(
            "this store keeps no import mark".into(),
        ))
    }

    /// Write the seed record (see [`seed`]): what the store says about the import it started from. Replaces the
    /// record already there; makes no event. The default refuses.
    async fn set_seed_record(&self, _record: &SeedRecord) -> Result<(), StoreError> {
        Err(StoreError::Unavailable(
            "this store keeps no seed record".into(),
        ))
    }

    /// Replace the stored workspace state (WP-062, see [`state`]) by `import`, in one transaction:
    /// every row that is new, changed or gone with its event, and the state mark with a new
    /// generation and no stale flag. The default refuses: a store that cannot keep the state
    /// cannot serve it.
    async fn replace_state(&self, _import: StateImport) -> Result<StateWritten, StoreError> {
        Err(StoreError::Unavailable(
            "this store keeps no workspace state".into(),
        ))
    }

    /// Write one view write (WP-064, see [`state`]): the view rows it puts and removes, the control with the new hash
    /// tokens, the mark's new revision and the engine's own `crm_state_event` rows, in ONE transaction - and only if the
    /// stored mark still has the change's generation and revision ([`StateWriteError::Moved`] otherwise, with nothing
    /// changed; a database fault is [`StateWriteError::Fault`]). The default refuses: a store that cannot keep the state
    /// cannot write it.
    async fn write_state_change(
        &self,
        _change: StateChange,
    ) -> Result<StateChangeWritten, StateWriteError> {
        Err(StateWriteError::Fault(StoreError::Unavailable(
            "this store keeps no workspace state".into(),
        )))
    }

    /// Write a change of the data model (WP-087, 3.2, see [`model`]), all or nothing. The default refuses, as above.
    async fn change_model(
        &self,
        _change: model::ModelChange,
    ) -> Result<model::ModelChanged, model::ModelError> {
        Err(model::ModelError::Fault(StoreError::Unavailable(
            "this store keeps no workspace state".into(),
        )))
    }

    /// Say that the stored workspace state is no longer the reference's (a mutation was forwarded
    /// to it): sets the stale flag of the state mark, with the instant and the reason. Does
    /// nothing when the store holds no state. Cleared by the next [`Store::replace_state`].
    async fn mark_state_stale(&self, _at: &str, _reason: &str) -> Result<(), StoreError> {
        Err(StoreError::Unavailable(
            "this store keeps no workspace state".into(),
        ))
    }

    /// This store's origin id (see "Events").
    fn origin(&self) -> &str;
}

/// An index over paths of a record's `data`.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct IndexSpec {
    /// Each path is under `data`: `["createdAt"]`, `["name", "lastName"]`.
    pub paths: Vec<Vec<String>>,
}

/// Whether the query planner can use an index yet.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum IndexState {
    Ready,
    Building,
}

/// The address of one record: workspace, object (its metadata id) and the
/// record's own id. The object names the table, the id the row in it (see
/// [`key`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct RecordKey {
    pub workspace: Uuid,
    pub object: Uuid,
    pub id: Uuid,
}

/// A list of changes applied together, all or none.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WriteBatch {
    /// The instant of the change, `"2026-11-18T09:30:00.000000Z"`.
    pub at: String,
    /// Who did it; opaque to the store, copied into each event.
    pub actor: serde_json::Value,
    pub changes: Vec<Change>,
    /// The model the batch was made from. The store refuses it with [`StoreError::ModelMoved`] when it holds another one now.
    /// `None` for who makes records without a model: the import, the migration, tests.
    pub model: Option<ModelStamp>,
}

impl WriteBatch {
    pub fn new(at: impl Into<String>, actor: serde_json::Value, changes: Vec<Change>) -> Self {
        WriteBatch {
            at: at.into(),
            actor,
            changes,
            model: None,
        }
    }
}

/// Which model a store holds, as its state mark says ([`StateMark::model`]). The stale flag is part of it: setting it moves no revision.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelStamp {
    pub generation: String,
    pub model_revision: u64,
    pub stale: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Change {
    /// A new row. Refused if the key exists.
    Create { key: RecordKey, data: Data },
    /// The row's whole `data` is replaced. Refused unless the row is at revision `expect`.
    Replace {
        key: RecordKey,
        data: Data,
        expect: u64,
        kind: ReplaceKind,
    },
    /// The row is removed. Refused unless the row is at revision `expect`.
    Remove { key: RecordKey, expect: u64 },
}

impl Change {
    /// The key this change addresses.
    pub fn key(&self) -> &RecordKey {
        match self {
            Change::Create { key, .. }
            | Change::Replace { key, .. }
            | Change::Remove { key, .. } => key,
        }
    }
}

/// Soft delete and restore are replacements; the kind only names the event.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ReplaceKind {
    Updated,
    Deleted,
    Restored,
}

/// The outcome of a successful [`Store::apply`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Applied {
    /// Per change, in order: the row's new revision; `None` for `Remove`.
    pub revisions: Vec<Option<u64>>,
    /// `seq` of the first event written; 0 if the batch was empty.
    pub first_seq: u64,
    pub last_seq: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EventKind {
    Created,
    Updated,
    Deleted,
    Restored,
    Destroyed,
    /// Many records of one object at once, by a change of the data model (WP-087, 3.7). It is no edit by a user: nobody is told of it.
    Model(ModelEdit),
}

/// What a change of the data model did to the records of one object. The record after it is [`crm_core::model_edit::apply_rules`] of the
/// record before it; where that is another document, the record's revision is one higher.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelEdit {
    /// The id of the change, as in the events of the state.
    pub change: String,
    pub rules: Vec<Rule>,
    pub revision_before: u64,
    pub revision_after: u64,
    /// The number of records edited.
    pub edited: u64,
}

impl EventKind {
    /// The name stored in `crm_event.kind`.
    pub fn as_str(&self) -> &'static str {
        match self {
            EventKind::Created => "created",
            EventKind::Updated => "updated",
            EventKind::Deleted => "deleted",
            EventKind::Restored => "restored",
            EventKind::Destroyed => "destroyed",
            EventKind::Model(_) => "model",
        }
    }

    /// The inverse of [`EventKind::as_str`], for the kinds that are told by their name alone.
    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "created" => EventKind::Created,
            "updated" => EventKind::Updated,
            "deleted" => EventKind::Deleted,
            "restored" => EventKind::Restored,
            "destroyed" => EventKind::Destroyed,
            _ => return None,
        })
    }
}

impl From<ReplaceKind> for EventKind {
    fn from(kind: ReplaceKind) -> Self {
        match kind {
            ReplaceKind::Updated => EventKind::Updated,
            ReplaceKind::Deleted => EventKind::Deleted,
            ReplaceKind::Restored => EventKind::Restored,
        }
    }
}

/// What an event is about: a record, or an object with all its records ([`EventKind::Model`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct EventKey {
    pub workspace: Uuid,
    pub object: Uuid,
    pub id: Option<Uuid>,
}

impl From<RecordKey> for EventKey {
    fn from(key: RecordKey) -> Self {
        EventKey {
            workspace: key.workspace,
            object: key.object,
            id: Some(key.id),
        }
    }
}

/// One entry of the durable event log.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Event {
    pub origin: String,
    pub seq: u64,
    pub batch: String,
    pub key: EventKey,
    pub kind: EventKind,
    pub before: Option<Data>,
    pub after: Option<Data>,
    pub actor: serde_json::Value,
    pub at: String,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum StoreError {
    /// `apply` refused; nothing was changed.
    #[error("the batch conflicts with the stored rows: {0:?}")]
    Conflict(Vec<Conflict>),
    /// `apply` refused; nothing was changed: the batch was made from another model than the store holds.
    #[error("the model of the workspace is no longer the one the batch was made from")]
    ModelMoved,
    /// The batch itself is malformed.
    #[error("invalid batch: {0}")]
    Invalid(String),
    /// The database refused a read statement.
    #[error("statement {index} refused: {message}")]
    Statement { index: usize, message: String },
    #[error("the query timed out")]
    Timeout,
    #[error("the store is unavailable: {0}")]
    Unavailable(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Conflict {
    pub index: usize,
    pub key: RecordKey,
    pub reason: ConflictReason,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConflictReason {
    AlreadyExists,
    Missing,
    RevisionMismatch { expected: u64, found: u64 },
}
