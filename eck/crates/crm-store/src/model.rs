//! A change of the data model as the store takes it (WP-087, 3.2): rows of the state, rules for records, tables, the row beside the
//! model, all or nothing in one transaction. What the parts mean together is judged before (`crm-gateway`, `state/model.rs`); the store
//! judges what only the records can tell.

use std::collections::{BTreeMap, BTreeSet};

use crm_core::model_edit::{ModelRefusal, RecordEdit};
use crm_state::viewstate::{StoredControl, StoredViewRow};
use uuid::Uuid;

use crate::{StateWriteError, StoreError};

#[derive(Debug, Clone, PartialEq)]
pub struct ModelChange {
    /// Written into the mark and into every event of the change: after an unclear commit the mark is asked for it.
    pub id: String,
    /// The instant of the change, `2026-12-25T10:00:00.000000Z`.
    pub at: String,
    /// Who did it, as in [`crate::WriteBatch`].
    pub actor: serde_json::Value,
    pub expect: ModelExpected,
    pub state: StateRows,
    /// `None`: no definition is touched, and the stored row stays.
    pub model: Option<ModelRow>,
    /// The objects made here, whose tables are defined. A table goes with the `RemoveAll` of its object.
    pub tables: Vec<Uuid>,
    /// At most one per object.
    pub records: Vec<RecordEdit>,
}

/// The state a change was made against: all three as the mark says them, or it is [`ModelError::Moved`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelExpected {
    pub generation: String,
    pub revision: u64,
    pub model_revision: u64,
}

/// What an edited state puts and removes, as `State::to_stored` gives it. A change of the model and a change of who may do what
/// (WP-077) write it by the same function, in a transaction of their own.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StateRows {
    /// (type, id, document text).
    pub put_entities: Vec<(String, String, String)>,
    pub remove_entities: Vec<(String, String)>,
    /// (root field, canonical arguments, text).
    pub put_roots: Vec<(String, String, String)>,
    pub remove_roots: Vec<(String, String)>,
    pub put_rows: Vec<StoredViewRow>,
    /// (kind, id).
    pub remove_rows: Vec<(String, String)>,
    /// (locale, the text of its `LocaleTexts`), those that changed.
    pub locales: Vec<(String, String)>,
    /// (collection, token) in the reference's order, whole.
    pub hashes: Vec<(String, String)>,
    /// Its `revision` is one more than the expected one.
    pub control: StoredControl,
    /// The number of view rows afterwards.
    pub view_rows: u64,
}

/// The row beside the import mark (3.5): in what the model differs from the imported one.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ModelRow {
    pub made: BTreeSet<Uuid>,
    /// Only objects of the mark: one made here and removed again is in neither list.
    pub removed: BTreeSet<Uuid>,
    /// The withheld keys of an object as they are now, in place of the mark's.
    pub withheld: BTreeMap<Uuid, BTreeSet<String>>,
    /// The id of the last change of a definition.
    pub change: Option<String>,
}

/// What a committed change wrote.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelChanged {
    pub revision: u64,
    pub model_revision: u64,
    /// Its events in the log of the state.
    pub first_seq: u64,
    pub last_seq: u64,
    pub edited: Vec<EditedObject>,
}

/// One object whose records a change edited, and its one event in the log of the records.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EditedObject {
    pub object: Uuid,
    pub records: u64,
    pub seq: u64,
}

/// Why a change was not written. Nothing was changed but, maybe, under `Unknown`.
#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum ModelError {
    /// The stored state is not the expected one: the change is planned again from the state read again.
    #[error("the stored state moved: {0}")]
    Moved(String),
    #[error("{0}")]
    Refused(ModelRefusal),
    #[error("{0}")]
    Fault(StoreError),
    /// The mark could not be asked whether the change landed.
    #[error("the outcome of the change is unknown: {0}")]
    Unknown(String),
}

impl From<StateWriteError> for ModelError {
    fn from(error: StateWriteError) -> ModelError {
        match error {
            StateWriteError::Moved(why) => ModelError::Moved(why),
            StateWriteError::Fault(why) => ModelError::Fault(why),
            StateWriteError::Unknown(why) => ModelError::Unknown(why),
        }
    }
}

/// The types of entities that are part of the model: what a snapshot is built from (WP-087, 2.4).
const MODEL_TYPES: [&str; 17] = [
    "Object",
    "Field",
    "MorphTail",
    "Index",
    "IndexField",
    "SearchField",
    "MinimalObjectMetadata",
    "Application",
    "ApplicationContentItem",
    "TimelineActivityType",
    "Workspace",
    "Role",
    "FieldPermission",
    "RolePermissionFlag",
    "PermissionFlag",
    "RowLevelPermissionPredicate",
    "RowLevelPermissionPredicateGroup",
];

/// Those that are not. `RoleHidden` holds identifiers and an instant, nothing a right is computed from.
const OTHER_TYPES: [&str; 7] = [
    "PageLayout",
    "PageLayoutTab",
    "PageLayoutWidget",
    "CommandMenuItem",
    "ViewFieldGroup",
    "RoleHidden",
    "Webhook",
];

const MODEL_ROOTS: [&str; 9] = [
    "objects",
    "fields",
    "minimalMetadata",
    "currentWorkspace",
    "findManyApplications",
    "getRoles",
    "getRole",
    "getPermissionFlags",
    "timelineActivityTypes",
];

const OTHER_ROOTS: [&str; 13] = [
    "getPageLayouts",
    "getPageLayout",
    "getPageLayoutTabs",
    "getPageLayoutTab",
    "getPageLayoutWidgets",
    "getPageLayoutWidget",
    "commandMenuItems",
    "commandMenuItem",
    "navigationMenuItems",
    "navigationMenuItem",
    "getViewFieldGroups",
    "getViewFieldGroup",
    "webhooks",
];

/// Do these rows make another model? A type or a root on neither list is refused: whoever adds one has to say what it is.
pub(crate) fn raises_model(rows: &StateRows) -> Result<bool, StoreError> {
    let types = rows.put_entities.iter().map(|(t, _, _)| t);
    let types = types.chain(rows.remove_entities.iter().map(|(t, _)| t));
    let roots = rows.put_roots.iter().map(|(f, _, _)| f);
    let roots = roots.chain(rows.remove_roots.iter().map(|(f, _)| f));
    let named = types
        .map(|t| ("type", t, MODEL_TYPES.as_slice(), OTHER_TYPES.as_slice()))
        .chain(roots.map(|f| ("root", f, MODEL_ROOTS.as_slice(), OTHER_ROOTS.as_slice())));
    let mut raises = !rows.locales.is_empty();
    for (what, name, model, other) in named {
        if model.contains(&name.as_str()) {
            raises = true;
        } else if !other.contains(&name.as_str()) {
            return Err(StoreError::Invalid(format!(
                "nothing says whether the {what} {name} is part of the model"
            )));
        }
    }
    Ok(raises)
}
