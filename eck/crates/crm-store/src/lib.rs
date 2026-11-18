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
//! **Runtime requirement.** The embedded engine needs deep stacks: run the
//! store on a multi-threaded Tokio runtime whose worker threads have at least
//! 10 MiB of stack (`Builder::thread_stack_size`), as the SurrealDB SDK's own
//! documentation asks. On the 2 MiB threads of a plain `#[tokio::test]` a
//! debug build overflows its stack (`eck/docs/notes/surrealdb-4-observed.md`).

use async_trait::async_trait;
use uuid::Uuid;

pub mod key;
mod schema;
mod standalone;

pub use key::{object_range, object_source, KEY_PROJECTION};
pub use standalone::{Options, StandaloneStore};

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

    /// This store's origin id (see "Events").
    fn origin(&self) -> &str;
}

/// The address of one record: workspace, object (its metadata id) and the
/// record's own id. See [`key`] for its string form.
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum EventKind {
    Created,
    Updated,
    Deleted,
    Restored,
    Destroyed,
}

impl EventKind {
    /// The name stored in `crm_event.kind`.
    pub fn as_str(self) -> &'static str {
        match self {
            EventKind::Created => "created",
            EventKind::Updated => "updated",
            EventKind::Deleted => "deleted",
            EventKind::Restored => "restored",
            EventKind::Destroyed => "destroyed",
        }
    }

    /// The inverse of [`EventKind::as_str`].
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

/// One entry of the durable event log.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Event {
    pub origin: String,
    pub seq: u64,
    pub batch: String,
    pub key: RecordKey,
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
