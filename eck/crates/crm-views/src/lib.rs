//! View editing (WP-064, part A): the rule, pure.
//!
//! Given the **caller** (flags, kind, user workspace), the **stored rows** it needs, what the workspace's metadata says about fields
//! and objects ([`Meta`]), **one mutation** of the seventeen the stock frontend sends, and a **source of ids and times**, [`apply`]
//! returns one of
//!
//! * [`Effects`]: the rows to put and to remove, the answer in the reference's shape, the events in the reference's order, the
//!   collections whose hash moves (each with a fresh token);
//! * a [`Refusal`](rules::Refusal) in one of the reference's four forms, word for word;
//! * [`Unsupported`](rules::Unsupported), with its reason: refused by name, never an effect.
//!
//! **The rule is found, not assumed**: every clause is one a recording of WP-064a shows (`tests/it/clauses.rs` names it; `tests/it/recorded.rs`
//! runs every recorded case); what no recording settles is `unsupported`. No message, operand, fill-in or hash of the reference is
//! a literal here: they are the data file `compat/view-rules.json`, derived by `corpus/tools/derive-view-rules.mjs`. The rule has no
//! I/O, no engine, no clock and no random source: ids, times and hash tokens come from the caller's [`Source`].
//!
//! The writes of navigation menu items (WP-075) are the module [`navigation`], with a data file and recordings of their own.

pub mod address;
mod apply;
pub mod coerce;
pub mod condition;
pub mod navigation;
pub mod rows;
pub mod rules;

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{json, Value};

pub use rows::{
    Kind, NavigationMenuItemRow, Row, Stored, ViewFieldGroupRef, ViewFieldRow, ViewFilterGroupRow,
    ViewFilterRow, ViewGroupRow, ViewRow, ViewSortRow,
};
pub use rules::{Refusal, Rules, Unsupported, REASONS};

/// Who asks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CallerKind {
    /// A signed-in user: it has a user workspace.
    User,
    /// An API key: no user workspace (a view it makes has no maker), and it cannot make an UNLISTED view.
    Key,
}

#[derive(Clone, Debug)]
pub struct Caller {
    pub kind: CallerKind,
    pub user_workspace_id: Option<String>,
    /// The permission flags the caller holds (`crm-perm::compute`), by name.
    pub flags: BTreeSet<String>,
}

/// What the rule needs to know about the workspace to make a row.
#[derive(Clone, Debug)]
pub struct Context {
    pub workspace_id: String,
    pub application_id: String,
}

#[derive(Clone, Debug)]
pub struct FieldMeta {
    pub object_metadata_id: String,
    pub field_type: String,
    pub universal_identifier: Option<String>,
    /// The values of the options of a SELECT field, in the order of the field.
    pub options: Vec<String>,
    /// `MANY_TO_ONE`, `ONE_TO_MANY`, ... of a relation field.
    pub relation_type: Option<String>,
    /// The object a RELATION field points at.
    pub relation_target_object_id: Option<String>,
    pub is_active: bool,
}

#[derive(Clone, Debug)]
pub struct ObjectMeta {
    /// The object's name field.
    pub label_identifier_field_metadata_id: Option<String>,
    /// The engine-owned default view of the object (key INDEX), if any.
    pub index_view_id: Option<String>,
    /// Whether the caller may read the object's records (`crm-perm`): a view of an object it may not read is `unsupported`.
    pub readable: bool,
}

#[derive(Clone, Debug, Default)]
pub struct Meta {
    pub fields: BTreeMap<String, FieldMeta>,
    pub objects: BTreeMap<String, ObjectMeta>,
}

/// Where the ids, the times and the hash tokens of a write come from.
pub trait Source {
    /// A new uuid.
    fn id(&mut self) -> String;
    /// The time of the write, as the reference writes it (`2026-11-22T06:07:45.388Z`).
    fn now(&mut self) -> String;
    /// A new opaque token for a collection hash (any value that was never used before).
    fn token(&mut self) -> String;
}

/// One mutation of the frontend with its variables as sent (the rule coerces them).
#[derive(Clone, Copy, Debug)]
pub struct Mutation<'a> {
    /// `createView`, `updateViewField`, ... (the field of the mutation, not the operation name).
    pub name: &'a str,
    pub variables: &'a Value,
}

/// One metadata event of the stream (`metadataEvents`).
#[derive(Clone, Debug, PartialEq)]
pub struct Event {
    /// `CREATED`, `UPDATED`, `DELETED`.
    pub event_type: &'static str,
    pub kind: Kind,
    pub record_id: String,
    pub updated_collection_hash: String,
    pub updated_fields: Option<Vec<String>>,
    pub before: Option<Value>,
    pub after: Option<Value>,
    pub diff: Option<Value>,
}

impl Event {
    pub fn to_value(&self) -> Value {
        json!({
            "type": self.event_type,
            "metadataName": self.kind.name(),
            "recordId": self.record_id,
            "updatedCollectionHash": self.updated_collection_hash,
            "properties": {
                "updatedFields": self.updated_fields,
                "before": self.before,
                "after": self.after,
                "diff": self.diff,
            }
        })
    }
}

/// What a write does. The caller (stage 2) commits `puts`, `removes` and the new hashes in one transaction, then sends the frames.
#[derive(Clone, Debug)]
pub struct Effects {
    pub puts: Vec<Row>,
    pub removes: Vec<(Kind, String)>,
    /// The root value of the GraphQL answer: a `View`, a list of rows, a row, or `true`. Nested lists are in the reference's
    /// shape (a view with its six lists); the selection is the gateway's to apply.
    pub answer: Value,
    /// The frames of `metadataEvents` after the commit, in order: one frame per kind of row of the write.
    pub frames: Vec<Vec<Event>>,
    /// The collections whose hash moves, each with its new token.
    pub hash_moves: Vec<(String, String)>,
}

#[derive(Clone, Debug)]
pub enum Outcome {
    Effects(Effects),
    Refusal(Refusal),
    Unsupported(Unsupported),
}

/// The function of Part A.
pub fn apply(
    rules: &Rules,
    caller: &Caller,
    context: &Context,
    meta: &Meta,
    stored: &Stored,
    mutation: Mutation<'_>,
    source: &mut dyn Source,
) -> Outcome {
    match apply::run(rules, caller, context, meta, stored, mutation, source) {
        Ok(e) => Outcome::Effects(e),
        Err(rules::Stop::Refuse(r)) => Outcome::Refusal(r),
        Err(rules::Stop::Unsupported(u)) => Outcome::Unsupported(u),
    }
}
