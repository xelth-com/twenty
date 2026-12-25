//! A change of the data model (WP-087, 3.2): what whoever plans one is given and gives back. The plan is a pure function of the state and
//! the caller; the method that runs it (`change.rs`) locks, checks, commits, swaps, sends the frames and answers.

use crm_core::model_edit::{ModelRefusal, RecordEdit};
use crm_state::edit::StateEdit;
use serde_json::Value;
use uuid::Uuid;

/// The document that asks and the right it needs: its selection is checked before anything is planned, and the answer is made by it before anything is written.
#[derive(Debug, Clone, Copy)]
pub struct Asked<'d> {
    pub query: &'d str,
    pub operation_name: Option<&'d str>,
    pub locale: &'d str,
    /// The permission flag the caller needs, `DATA_MODEL` for the data model. The method judges it, in every attempt, before the plan.
    pub right: &'d str,
}

pub enum Planned {
    Change(Box<Plan>),
    /// In the reference's words; nothing is written.
    Refused {
        status: u16,
        body: Value,
    },
    /// Refused by name.
    Unsupported(String),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Plan {
    pub state: StateEdit,
    /// At most one per object.
    pub records: Vec<RecordEdit>,
    /// In their order, one list per collection and kind of change.
    pub frames: Vec<Vec<ModelEvent>>,
    /// What the mutation answers, in the stored form: an entity is `{"$ref": <type>, "id": <id>}` and is read from the state after the
    /// change, a removed one from the state before.
    pub answer: Value,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModelEventKind {
    Created,
    Updated,
    Deleted,
}

/// One metadata event of the stream. It says no hash: the token of its collection is made with the state after the change.
#[derive(Debug, Clone, PartialEq)]
pub struct ModelEvent {
    /// The collection as the stream names it, `objectMetadata`.
    pub collection: String,
    pub kind: ModelEventKind,
    pub id: String,
    pub before: Option<Value>,
    pub after: Option<Value>,
    pub updated_fields: Option<Vec<String>>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum ModelVerdict {
    /// Committed, or a plan of nothing, which calls no store. The answer is the selected one, in the caller's language.
    Done {
        answer: Value,
        /// (object, records edited).
        edited: Vec<(Uuid, u64)>,
    },
    Refused {
        status: u16,
        body: Value,
    },
    /// The records do not allow it; the caller has the reference's words.
    Failed(ModelRefusal),
    Unsupported(String),
    /// The state moved in every attempt; nothing is written.
    Moved,
    /// A fault; nothing is written.
    Store(String),
    /// Nobody can tell whether it was written: the state in memory is dropped, and the client is told not to repeat it.
    Unknown(String),
}
