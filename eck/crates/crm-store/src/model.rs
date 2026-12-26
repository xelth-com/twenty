//! A change of the data model as the store takes it (WP-087, 3.2): rows of the state, rules for records, tables, the row beside the
//! model, all or nothing in one transaction. What the parts mean together is judged before (`crm-gateway`, `state/model.rs`); the store
//! judges what only the records can tell.

use std::collections::{BTreeMap, BTreeSet};

use crm_core::model_edit::{ModelRefusal, RecordEdit};
use crm_state::norm::State;
use crm_state::viewstate::{StoredControl, StoredViewRow};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::{StateWriteError, StoreError};

/// How much one change may do to records, all its objects together (WP-087, 3.6): other writes wait for it, and are to wait no longer than
/// about two seconds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ModelLimits {
    /// Records edited.
    pub edits: u64,
    /// Records of the tables a rule or a condition passes over.
    pub looks: u64,
}

/// PROVISIONAL: from the probe of `tests/it/edit_probe.rs` in a DEVELOPMENT build on a busy machine, 2.66 ms an edit and 0.19 ms a look. The
/// release run of WP-097 replaces both.
pub const MODEL_LIMITS: ModelLimits = ModelLimits {
    edits: 750,
    looks: 10_000,
};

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

type Named = (String, String);

/// What is in `new` and not the same in `old`, and what is no longer in it.
fn between<T: PartialEq>(
    old: Vec<(Named, T)>,
    new: Vec<(Named, T)>,
) -> (Vec<(Named, T)>, Vec<Named>) {
    let mut old: BTreeMap<Named, T> = old.into_iter().collect();
    let put = new
        .into_iter()
        .filter(|(key, value)| old.remove(key).as_ref() != Some(value))
        .collect();
    (put, old.into_keys().collect())
}

impl StateRows {
    /// What makes the state `before` the state `after`; the texts of the locales are not part of a state.
    pub fn between(before: &State, after: &State) -> StateRows {
        let (old, new) = (before.to_stored(), after.to_stored());
        let named = |all: Vec<(String, String, String)>| {
            all.into_iter().map(|(a, b, text)| ((a, b), text)).collect()
        };
        let flat = |all: Vec<(Named, String)>| {
            all.into_iter().map(|((a, b), text)| (a, b, text)).collect()
        };
        let view_rows = new.view_rows.len() as u64;
        let rows = |all: Vec<StoredViewRow>| {
            let row = |r: StoredViewRow| ((r.kind, r.id), (r.ord, r.text));
            all.into_iter().map(row).collect()
        };
        let (put_entities, remove_entities) = between(named(old.entities), named(new.entities));
        let (put_roots, remove_roots) = between(named(old.roots), named(new.roots));
        let (put_rows, remove_rows) = between(rows(old.view_rows), rows(new.view_rows));
        let row = |((kind, id), (ord, text))| StoredViewRow {
            kind,
            id,
            ord,
            text,
        };
        StateRows {
            put_entities: flat(put_entities),
            remove_entities,
            put_roots: flat(put_roots),
            remove_roots,
            put_rows: put_rows.into_iter().map(row).collect(),
            remove_rows,
            locales: Vec::new(),
            hashes: new.hashes,
            control: new.control,
            view_rows,
        }
    }
}

/// The row beside the import mark (3.5): in what the model differs from the imported one.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ModelRow {
    pub made: BTreeSet<Uuid>,
    /// Only objects of the mark: one made here and removed again is in neither list.
    pub removed: BTreeSet<Uuid>,
    /// The withheld keys of an object as they are now, in place of the mark's.
    pub withheld: BTreeMap<Uuid, BTreeSet<String>>,
    /// The id of the last change of a definition.
    pub change: Option<String>,
}

impl ModelRow {
    pub(crate) fn to_text(&self) -> String {
        serde_json::to_string(self).expect("lists of ids and keys")
    }

    pub(crate) fn from_text(text: &str) -> Result<ModelRow, StoreError> {
        serde_json::from_str(text).map_err(|e| {
            StoreError::Unavailable(format!("the row beside the model is not readable: {e}"))
        })
    }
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

impl From<ModelError> for StateWriteError {
    fn from(error: ModelError) -> StateWriteError {
        match error {
            ModelError::Moved(why) => StateWriteError::Moved(why),
            ModelError::Fault(why) => StateWriteError::Fault(why),
            ModelError::Unknown(why) => StateWriteError::Unknown(why),
            ModelError::Refused(why) => {
                StateWriteError::Fault(StoreError::Invalid(why.to_string()))
            }
        }
    }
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

/// What rows of the state are about (WP-087, 2.4). Anything but views makes another model: a snapshot is built from it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Touched {
    Views,
    Rights,
    Definitions,
}

const DEFINITION_TYPES: [&str; 11] = [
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
];

const RIGHT_TYPES: [&str; 6] = [
    "Role",
    "FieldPermission",
    "RolePermissionFlag",
    "PermissionFlag",
    "RowLevelPermissionPredicate",
    "RowLevelPermissionPredicateGroup",
];

/// `RoleHidden` holds identifiers and an instant, nothing a right is computed from.
const VIEW_TYPES: [&str; 7] = [
    "PageLayout",
    "PageLayoutTab",
    "PageLayoutWidget",
    "CommandMenuItem",
    "ViewFieldGroup",
    "RoleHidden",
    "Webhook",
];

const DEFINITION_ROOTS: [&str; 6] = [
    "objects",
    "fields",
    "minimalMetadata",
    "currentWorkspace",
    "findManyApplications",
    "timelineActivityTypes",
];

const RIGHT_ROOTS: [&str; 3] = ["getRoles", "getRole", "getPermissionFlags"];

const VIEW_ROOTS: [&str; 13] = [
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

/// The most that is touched by these rows. A type or a root on no list is refused: whoever adds one has to say what it is.
pub fn touched(rows: &StateRows) -> Result<Touched, StoreError> {
    let types = rows.put_entities.iter().map(|(t, _, _)| t);
    let types = types.chain(rows.remove_entities.iter().map(|(t, _)| t));
    let roots = rows.put_roots.iter().map(|(f, _, _)| f);
    let roots = roots.chain(rows.remove_roots.iter().map(|(f, _)| f));
    let types = types.map(|name| {
        let lists: [&[&str]; 3] = [&DEFINITION_TYPES, &RIGHT_TYPES, &VIEW_TYPES];
        ("type", name, lists)
    });
    let roots = roots.map(|name| {
        let lists: [&[&str]; 3] = [&DEFINITION_ROOTS, &RIGHT_ROOTS, &VIEW_ROOTS];
        ("root", name, lists)
    });
    let mut most = match rows.locales.is_empty() {
        true => Touched::Views,
        false => Touched::Rights,
    };
    for (what, name, lists) in types.chain(roots) {
        let kinds = [Touched::Definitions, Touched::Rights, Touched::Views];
        let place = lists.iter().position(|list| list.contains(&name.as_str()));
        let Some(place) = place else {
            return Err(StoreError::Invalid(format!(
                "nothing says whether the {what} {name} is part of the model"
            )));
        };
        most = most.max(kinds[place]);
    }
    Ok(most)
}

/// Do these rows make another model?
pub(crate) fn raises_model(rows: &StateRows) -> Result<bool, StoreError> {
    Ok(touched(rows)? > Touched::Views)
}
