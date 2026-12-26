//! Workspace state (WP-062): the normalised copy of what the metadata API answers, kept in two
//! tables of their own - `crm_state_entity` (one row per entity: its type, its id, its document as
//! JSON text) and `crm_state_root` (one row per root query field and argument form: the top of the
//! answer as JSON text) - and the state mark `crm_state_mark:current`.
//!
//! The documents are **text**, not nested objects: the engine returns the keys of an object sorted,
//! and the key order of a JSON value of the workspace (a field's `settings`, a view's `value`) is part
//! of the answer. The store does not read the text; the layer above ([`crm-state`]) makes and reads it.
//!
//! Written by [`Store::replace_state`]: the whole state in one transaction, every row that is new,
//! changed or gone with its event in `crm_state_event` (its own sequence `crm_state_seq:current`),
//! the mark with a new generation and no stale flag. A forwarded mutation of the reference sets the
//! stale flag ([`Store::mark_state_stale`]): the copy is then not the reference's, and the gateway
//! serves nothing from it until an import has replaced it.
//!
//! **Format 2** (WP-064). The six kinds of view rows (a view and its children as flat rows: one table row
//! each in `crm_state_view_row`, with its place `ord` in the physical order and the row's JSON text with only
//! the keys the import had) and the rest of what a view write needs (`crm_state_control:current`: the next
//! place, the workspace's own application, the order of the view field groups, and the collection hash tokens
//! in the reference's order) are kept besides the entities and roots. What is written is what
//! `crm_state::State::to_stored` gives, and what is read back is what `State::from_stored` takes
//! ([`StoredState`]). The mark carries the format and the state revision. A store of format 1 (no number, no
//! view rows) is told by its mark: the layer above stops with the command that imports again.
//!
//! **The locales** (WP-083): `crm_state_locale`, one row per locale besides the state's own, holding as JSON text what the reference shows
//! differently there (`crm_state::locale::LocaleTexts`, with a format number of its own). Written and removed with an import, listed in
//! the mark, never part of an event. A store without them is still of the current format: it answers in the state's own language only.
//!
//! Read back with [`read_state_mark`] and [`read_state_rows`], ordinary [`Store::read`]s.

use crm_state::viewstate::{StoredControl, StoredState, StoredViewRow};
use serde_json::{json, Value};

use crate::mark::{import_mark_of, IMPORT_MARK};
use crate::model::ModelRow;
use crate::{Bindings, Data, ImportMark, ModelStamp, Store, StoreError};

/// The version of the mark's JSON form: 2 carries `format`, `revision` and `view_rows`; version 1 is the
/// mark of a store whose state is of format 1, read as such and nothing more.
pub const STATE_MARK_VERSION: u64 = 2;

/// What an import hands to [`Store::replace_state`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StateImport {
    /// The state's format (`crm_state::viewstate::STATE_FORMAT`); anything else is refused.
    pub format: u32,
    /// (type name, id, document text).
    pub entities: Vec<(String, String, String)>,
    /// (root field, canonical arguments, top text).
    pub roots: Vec<(String, String, String)>,
    /// The view rows.
    pub view_rows: Vec<StoredViewRow>,
    /// (collection name, token) in the reference's order.
    pub hashes: Vec<(String, String)>,
    /// What a view write needs besides the rows; `revision` is the state revision.
    pub control: StoredControl,
    /// The reference the state was read from, e.g. `Twenty v2.59.3`.
    pub reference: String,
    /// The origin (scheme, host, port) of the source's URL, never its path.
    pub source: String,
    /// The instant of the import, `2026-11-20T10:00:00.000000Z`.
    pub at: String,
    /// What was left out of the import (a field, a root), as short sentences.
    pub left_out: Vec<String>,
    /// (locale, the text of its `LocaleTexts`).
    pub locales: Vec<(String, String)>,
}

impl StateImport {
    /// An import from the stored form `State::to_stored` gives.
    pub fn from_stored(
        stored: StoredState,
        reference: String,
        source: String,
        at: String,
        left_out: Vec<String>,
    ) -> StateImport {
        StateImport {
            format: stored.format,
            entities: stored.entities,
            roots: stored.roots,
            view_rows: stored.view_rows,
            hashes: stored.hashes,
            control: stored.control,
            reference,
            source,
            at,
            left_out,
            locales: Vec::new(),
        }
    }

    pub fn with_locales(mut self, locales: Vec<(String, String)>) -> StateImport {
        self.locales = locales;
        self
    }
}

/// One view write as the store takes it ([`Store::write_state_change`]): the rows it puts and removes, the control with the new
/// hash tokens and the new revision, and the state it is made against. The store applies it in ONE transaction, with the
/// engine's own `crm_state_event` rows of the change, **only if** the stored mark still has `expect_generation` and
/// `expect_revision`: the revision restarts with every import, so the two are compared together, never the revision alone.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StateChange {
    /// The change's own id (WP-064 stage 3, part C): written into the mark in the same transaction, so that after a commit
    /// whose outcome the store was not told it can read the mark again and see whether this change landed.
    pub id: String,
    /// The generation of the mark the change was made against.
    pub expect_generation: String,
    /// The revision of the mark the change was made against; the mark gets `control.revision` (it must be one more).
    pub expect_revision: u64,
    /// The view rows that are new or changed (place and text as `State::to_stored` gives them).
    pub put_rows: Vec<StoredViewRow>,
    /// The view rows that are gone, (kind, id).
    pub remove_rows: Vec<(String, String)>,
    /// The entities that are gone, (type, id): a destroyed view's view field groups. A type that is part of the model is refused.
    pub remove_entities: Vec<(String, String)>,
    /// The hash tokens after the change, in the reference's order.
    pub hashes: Vec<(String, String)>,
    /// The control after the change; its `revision` is the new one.
    pub control: StoredControl,
    /// The number of view rows after the change (the mark's `view_rows`).
    pub view_rows: u64,
    /// The instant of the change, `2026-11-22T10:00:00.000000Z`.
    pub at: String,
}

/// What a committed change wrote.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StateChangeWritten {
    /// The mark's revision now.
    pub revision: u64,
    /// The events written (`crm_state_event`), `first_seq` to `last_seq`.
    pub first_seq: u64,
    pub last_seq: u64,
}

/// Why a change was not written. Nothing was changed in either case.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum StateWriteError {
    /// The stored state is not the one the change was made against: the mark's generation or revision differs, or the
    /// transaction met a `TransactionConflict` ("this transaction can be retried"). The caller reads the state again and
    /// makes its change again.
    #[error("the stored state moved: {0}")]
    Moved(String),
    /// Anything else: the change itself is malformed, the store holds no usable state, the database refused a statement.
    /// Never to be retried as if it were "moved".
    #[error("{0}")]
    Fault(StoreError),
    /// The commit reported an error that is not a conflict and the mark could not be read again: whether the change landed
    /// is **not known**. The caller drops what it holds of the state and makes everyone read it again (WP-064 stage 3, C).
    #[error("the outcome of the state change is unknown: {0}")]
    Unknown(String),
}

/// What a replacement changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct StateWritten {
    pub created: usize,
    pub updated: usize,
    pub removed: usize,
    pub unchanged: usize,
    /// The events written (entities, roots, view rows, the control), `first_seq` to `last_seq`; 0 when there were none.
    pub first_seq: u64,
    pub last_seq: u64,
}

/// Why the stored state is no longer the reference's.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StateStale {
    pub at: String,
    pub reason: String,
}

/// The state mark: that this store holds an import of the workspace's state, which one, and whether
/// it is still the reference's.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StateMark {
    /// The format of the stored state: 2, or 1 for a store imported before view rows (never read as state).
    pub format: u32,
    /// The state revision (format 2): one more for every applied write.
    pub revision: u64,
    /// The revision at which the model last changed (WP-087, 2.4). A mark written before it was kept reads as 0: it is only ever
    /// compared with itself.
    pub model_revision: u64,
    /// The number of view rows (format 2).
    pub view_rows: u64,
    /// Changes with every replacement: a reader that holds the state in memory reloads when it
    /// sees another one.
    pub generation: String,
    pub reference: String,
    pub source: String,
    pub at: String,
    pub entities: u64,
    pub roots: u64,
    pub left_out: Vec<String>,
    pub stale: Option<StateStale>,
    /// The id of the last state change written (WP-064 stage 3, part C); `None`: no change recorded - an import, or a store
    /// written before the id was kept.
    pub change: Option<String>,
    /// The locales whose texts the store holds besides the state's own language.
    pub locales: Vec<String>,
}

impl StateMark {
    /// Which model the store holds.
    pub fn model(&self) -> ModelStamp {
        ModelStamp {
            generation: self.generation.clone(),
            model_revision: self.model_revision,
            stale: self.stale.is_some(),
        }
    }

    pub fn to_data(&self) -> Data {
        let Value::Object(map) = json!({
            "version": STATE_MARK_VERSION,
            "format": self.format,
            "revision": self.revision,
            "model_revision": self.model_revision,
            "view_rows": self.view_rows,
            "generation": self.generation,
            "reference": self.reference,
            "source": self.source,
            "at": self.at,
            "entities": self.entities,
            "roots": self.roots,
            "left_out": self.left_out,
            "stale": self.stale.as_ref().map(|s| json!({"at": s.at, "reason": s.reason})),
            "change": self.change,
            "locales": self.locales,
        }) else {
            unreachable!("a JSON object literal")
        };
        map
    }

    pub fn from_data(data: &Data) -> Result<StateMark, String> {
        let text = |name: &str| -> Result<String, String> {
            data.get(name)
                .and_then(Value::as_str)
                .map(str::to_owned)
                .ok_or_else(|| format!("the state mark's `{name}` is not text"))
        };
        let count = |name: &str| -> Result<u64, String> {
            data.get(name)
                .and_then(Value::as_u64)
                .ok_or_else(|| format!("the state mark's `{name}` is not a whole number"))
        };
        // Version 1 is the mark of a state of format 1: it is read so that whoever opens the store can say what to
        // do (import again); it carries no format, no revision and no view rows.
        let (format, revision, view_rows) = match data.get("version").and_then(Value::as_u64) {
            Some(1) => (1u32, 0u64, 0u64),
            Some(STATE_MARK_VERSION) => (
                u32::try_from(count("format")?)
                    .map_err(|_| "the state mark's `format` is too large".to_string())?,
                count("revision")?,
                count("view_rows")?,
            ),
            other => {
                return Err(format!(
                    "the state mark has version {other:?}; this code reads versions 1 and {STATE_MARK_VERSION}"
                ))
            }
        };
        let texts = |name: &str| -> Result<Vec<String>, String> {
            match data.get(name) {
                None | Some(Value::Null) => Ok(Vec::new()),
                Some(Value::Array(items)) => items
                    .iter()
                    .map(|i| {
                        i.as_str()
                            .map(str::to_owned)
                            .ok_or_else(|| format!("the state mark's `{name}` holds a non-text"))
                    })
                    .collect(),
                Some(_) => Err(format!("the state mark's `{name}` is not a list")),
            }
        };
        let model_revision = match data.get("model_revision") {
            None => 0,
            Some(_) => count("model_revision")?,
        };
        let left_out = texts("left_out")?;
        let locales = texts("locales")?;
        let stale = match data.get("stale") {
            None | Some(Value::Null) => None,
            Some(Value::Object(s)) => Some(StateStale {
                at: s.get("at").and_then(Value::as_str).unwrap_or("").to_owned(),
                reason: s
                    .get("reason")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_owned(),
            }),
            Some(_) => return Err("the state mark's `stale` is neither null nor an object".into()),
        };
        let change = match data.get("change") {
            None | Some(Value::Null) => None,
            Some(Value::String(s)) => Some(s.clone()),
            Some(_) => return Err("the state mark's `change` is neither null nor text".into()),
        };
        Ok(StateMark {
            change,
            format,
            revision,
            model_revision,
            view_rows,
            generation: text("generation")?,
            reference: text("reference")?,
            source: text("source")?,
            at: text("at")?,
            entities: count("entities")?,
            roots: count("roots")?,
            left_out,
            stale,
            locales,
        })
    }
}

/// The mark in the first row of a statement's result, or `None` when there is no row.
fn mark_of(result: Option<&Value>) -> Result<Option<StateMark>, StoreError> {
    let Some(row) = result
        .and_then(Value::as_array)
        .and_then(|rows| rows.first())
    else {
        return Ok(None);
    };
    let Some(Value::Object(data)) = row.get("data") else {
        return Err(StoreError::Unavailable(
            "the state mark row has no `data` object".into(),
        ));
    };
    StateMark::from_data(data)
        .map(Some)
        .map_err(StoreError::Unavailable)
}

/// The state mark of a store, or `None` when it holds no imported state.
pub async fn read_state_mark(store: &dyn Store) -> Result<Option<StateMark>, StoreError> {
    let results = store
        .read("SELECT data FROM crm_state_mark:current", Bindings::new())
        .await?;
    mark_of(results.first())
}

/// The stored text of a locale, with the mark it was read under (one read). `None`: the store does not hold the locale.
pub async fn read_state_locale(
    store: &dyn Store,
    locale: &str,
) -> Result<Option<(StateMark, String)>, StoreError> {
    let mut bindings = Bindings::new();
    bindings.insert("locale".into(), Value::String(locale.to_owned()));
    let results = store
        .read(
            "SELECT data FROM crm_state_mark:current; \
             SELECT text FROM crm_state_locale WHERE locale = $locale",
            bindings,
        )
        .await?;
    let Some(mark) = mark_of(results.first())?.filter(|m| m.locales.iter().any(|l| l == locale))
    else {
        return Ok(None);
    };
    match results
        .get(1)
        .and_then(Value::as_array)
        .and_then(|rows| rows.first())
    {
        Some(row) => Ok(Some((mark, row_text(row, "text")?))),
        None => Err(StoreError::Unavailable(format!(
            "the state mark lists the locale {locale} and its texts are not stored: the state is damaged; import it again"
        ))),
    }
}

/// In what the model differs from the imported one; `None`: it was never changed here.
pub async fn read_model_row(store: &dyn Store) -> Result<Option<ModelRow>, StoreError> {
    let query = "SELECT text FROM crm_state_control:model";
    let results = store.read(query, Bindings::new()).await?;
    model_row_of(results.first())
}

fn model_row_of(rows: Option<&Value>) -> Result<Option<ModelRow>, StoreError> {
    let row = rows.and_then(Value::as_array).and_then(|rows| rows.first());
    row.map(|row| ModelRow::from_text(&row_text(row, "text")?))
        .transpose()
}

/// The stored texts of every locale as (locale, text), as [`StateImport::locales`] takes them, in the order of their names. The rows and
/// the mark's list are one: a row the mark does not list, or a listed one that is not there, is a damaged state.
pub async fn read_state_locales(store: &dyn Store) -> Result<Vec<(String, String)>, StoreError> {
    let results = store
        .read(
            "SELECT data FROM crm_state_mark:current; SELECT locale, text FROM crm_state_locale",
            Bindings::new(),
        )
        .await?;
    let mut listed = mark_of(results.first())?
        .map(|m| m.locales)
        .unwrap_or_default();
    let mut rows = Vec::new();
    for row in results
        .get(1)
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        rows.push((row_text(row, "locale")?, row_text(row, "text")?));
    }
    listed.sort();
    rows.sort();
    if !rows.iter().map(|(l, _)| l).eq(listed.iter()) {
        return Err(StoreError::Unavailable(format!(
            "the state mark lists the locales {listed:?} and the stored texts are those of {:?}: the state is damaged; import it again",
            rows.iter().map(|(l, _)| l).collect::<Vec<_>>()
        )));
    }
    Ok(rows)
}

/// The stored state as `crm_state::State::from_stored` takes it: every entity as (type, id, text), every root as
/// (field, canonical arguments, text), every view row, the hash tokens and the control, with the format and the
/// revision of the mark. A store of format 1 gives its entities and roots, **no** view rows and the format 1:
/// `from_stored` refuses it by name. A store with no mark is an error (see [`read_state`]).
pub async fn read_state_rows(store: &dyn Store) -> Result<StoredState, StoreError> {
    read_state(store).await.map(|(_, rows)| rows)
}

/// The mark and the rows of the stored state in **one** read (one read-only transaction, so they are of one moment): what
/// a gateway needs to build its in-memory state and to know which generation and revision it is. A store that holds no mark
/// is an error, never "format 2": with writes, a state without its mark cannot be told from one that is half written.
pub async fn read_state(store: &dyn Store) -> Result<(StateMark, StoredState), StoreError> {
    let results = store.read(STATE_ROWS, Bindings::new()).await?;
    state_of(&results)?.ok_or_else(|| {
        StoreError::Unavailable("the store holds no workspace state (no state mark)".into())
    })
}

/// What a store holds of its workspace besides the records.
#[derive(Debug, Clone)]
pub struct StoredWorkspace {
    /// Which records were imported; `None`: the store has no import mark.
    pub import: Option<ImportMark>,
    /// `None`: the store holds no workspace state.
    pub state: Option<(StateMark, StoredState)>,
    /// In what the model differs from the imported one; `None`: it was never changed here.
    pub model: Option<ModelRow>,
}

/// The import mark and the stored state in **one** read: which objects are served and what they are has to be of one moment.
pub async fn read_workspace(store: &dyn Store) -> Result<StoredWorkspace, StoreError> {
    let query = format!("{STATE_ROWS}; SELECT text FROM crm_state_control:model; {IMPORT_MARK}");
    let results = store.read(&query, Bindings::new()).await?;
    Ok(StoredWorkspace {
        import: import_mark_of(results.last())?,
        state: state_of(&results)?,
        model: model_row_of(results.get(5))?,
    })
}

const STATE_ROWS: &str = "SELECT data FROM crm_state_mark:current; \
     SELECT type_name, entity_id, doc FROM crm_state_entity ORDER BY type_name, entity_id; \
     SELECT field, args, top FROM crm_state_root ORDER BY field, args; \
     SELECT kind, row_id, ord, text FROM crm_state_view_row ORDER BY kind, row_id; \
     SELECT text FROM crm_state_control:current";

/// The state in the results of [`STATE_ROWS`]; `None` when there is no mark.
fn state_of(results: &[Value]) -> Result<Option<(StateMark, StoredState)>, StoreError> {
    let Some(mark) = mark_of(results.first())? else {
        return Ok(None);
    };
    let rows_of = |index: usize| -> &[Value] {
        results
            .get(index)
            .and_then(Value::as_array)
            .map(Vec::as_slice)
            .unwrap_or_default()
    };
    let triples =
        |index: usize, names: [&str; 3]| -> Result<Vec<(String, String, String)>, StoreError> {
            rows_of(index)
                .iter()
                .map(|row| {
                    Ok((
                        row_text(row, names[0])?,
                        row_text(row, names[1])?,
                        row_text(row, names[2])?,
                    ))
                })
                .collect()
        };
    let mut view_rows = Vec::new();
    for row in rows_of(3) {
        let ord = row.get("ord").and_then(Value::as_u64).ok_or_else(|| {
            StoreError::Unavailable("a stored view row has no whole number `ord`".into())
        })?;
        view_rows.push(StoredViewRow {
            kind: row_text(row, "kind")?,
            id: row_text(row, "row_id")?,
            ord,
            text: row_text(row, "text")?,
        });
    }
    let (hashes, mut control) = match rows_of(4).first() {
        Some(row) => control_from_text(&row_text(row, "text")?).map_err(StoreError::Unavailable)?,
        // a state of the current format always has its control (written with every import and every write): one without it is damaged
        None if mark.format == crm_state::viewstate::STATE_FORMAT => {
            return Err(StoreError::Unavailable(format!(
                "the stored state of format {} has no control record (crm_state_control:current): it is damaged; import it again",
                mark.format
            )))
        }
        None => (Vec::new(), StoredControl::default()),
    };
    control.revision = mark.revision;
    let rows = StoredState {
        format: mark.format,
        entities: triples(1, ["type_name", "entity_id", "doc"])?,
        roots: triples(2, ["field", "args", "top"])?,
        view_rows,
        hashes,
        control,
    };
    // the mark counts what the import and every write left: rows that differ from it are a damaged state (WP-064 stage 3, K)
    if mark.format == crm_state::viewstate::STATE_FORMAT {
        for (what, held, counted) in [
            ("view rows", rows.view_rows.len() as u64, mark.view_rows),
            ("entities", rows.entities.len() as u64, mark.entities),
            ("roots", rows.roots.len() as u64, mark.roots),
        ] {
            if held != counted {
                return Err(StoreError::Unavailable(format!(
                    "the stored state holds {held} {what} and its mark counts {counted}: it is damaged; import it again"
                )));
            }
        }
    }
    Ok(Some((mark, rows)))
}

fn row_text(row: &Value, name: &str) -> Result<String, StoreError> {
    row.get(name)
        .and_then(Value::as_str)
        .map(str::to_owned)
        .ok_or_else(|| StoreError::Unavailable(format!("a stored state row has no text `{name}`")))
}

/// The text of `crm_state_control:current`: JSON with the hash tokens (in order) and the control (the revision
/// is the mark's, not part of the text).
pub fn control_text(hashes: &[(String, String)], control: &StoredControl) -> String {
    let mut text = json!({
        "hashes": hashes.iter().map(|(c, t)| json!([c, t])).collect::<Vec<_>>(),
        "next_ord": control.next_ord,
        "custom_application_id": control.custom_application_id,
        "field_group_order": control
            .field_group_order
            .iter()
            .map(|(v, ids)| json!([v, ids]))
            .collect::<Vec<_>>(),
    });
    // only where there is one, so that the control of an import reads as it did before there were locales
    if !control.named.is_empty() {
        text["named"] = json!(control.named);
    }
    text.to_string()
}

type Hashes = Vec<(String, String)>;

/// The inverse of [`control_text`]; anything that does not fit is an error that says what.
pub fn control_from_text(text: &str) -> Result<(Hashes, StoredControl), String> {
    let bad = |what: &str| format!("the stored state control: {what}");
    let Value::Object(map) =
        serde_json::from_str::<Value>(text).map_err(|e| bad(&e.to_string()))?
    else {
        return Err(bad("not an object"));
    };
    let pair = |v: &Value, what: &str| -> Result<(String, Value), String> {
        match v.as_array().map(Vec::as_slice) {
            Some([Value::String(a), b]) => Ok((a.clone(), b.clone())),
            _ => Err(bad(what)),
        }
    };
    let mut hashes = Vec::new();
    for h in map
        .get("hashes")
        .and_then(Value::as_array)
        .ok_or_else(|| bad("`hashes` is not a list"))?
    {
        let (collection, token) = pair(h, "a hash is not [collection, token]")?;
        let Value::String(token) = token else {
            return Err(bad("a hash token is not text"));
        };
        if hashes.iter().any(|(c, _)| *c == collection) {
            return Err(bad(&format!(
                "the collection {collection} has a hash token twice"
            )));
        }
        hashes.push((collection, token));
    }
    let mut field_group_order = Vec::new();
    for g in map
        .get("field_group_order")
        .and_then(Value::as_array)
        .ok_or_else(|| bad("`field_group_order` is not a list"))?
    {
        let (view, ids) = pair(g, "a field group order is not [view, [ids]]")?;
        let ids = ids
            .as_array()
            .ok_or_else(|| bad("a field group order's ids are not a list"))?
            .iter()
            .map(|i| {
                i.as_str()
                    .map(str::to_owned)
                    .ok_or_else(|| bad("a field group id is not text"))
            })
            .collect::<Result<Vec<_>, _>>()?;
        field_group_order.push((view, ids));
    }
    let named = match map.get("named") {
        None => Vec::new(),
        Some(Value::Array(ids)) => ids
            .iter()
            .map(|i| {
                i.as_str()
                    .map(str::to_owned)
                    .ok_or_else(|| bad("a named view's id is not text"))
            })
            .collect::<Result<Vec<_>, _>>()?,
        Some(_) => return Err(bad("`named` is not a list")),
    };
    let control = StoredControl {
        revision: 0,
        next_ord: map
            .get("next_ord")
            .and_then(Value::as_u64)
            .ok_or_else(|| bad("`next_ord` is not a whole number"))?,
        custom_application_id: match map.get("custom_application_id") {
            Some(Value::Null) | None => None,
            Some(Value::String(s)) => Some(s.clone()),
            Some(_) => return Err(bad("`custom_application_id` is neither null nor text")),
        },
        field_group_order,
        named,
    };
    Ok((hashes, control))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mark() -> StateMark {
        StateMark {
            format: crm_state::viewstate::STATE_FORMAT,
            revision: 3,
            model_revision: 2,
            view_rows: 756,
            generation: "g1".into(),
            reference: "Twenty v2.59.3".into(),
            source: "http://127.0.0.1:3411".into(),
            at: "2026-11-20T10:00:00.000000Z".into(),
            entities: 3851,
            roots: 73,
            left_out: vec!["Webhook.secret".into()],
            stale: None,
            change: None,
            locales: vec!["de-DE".into()],
        }
    }

    #[test]
    fn a_mark_without_a_change_id_is_no_change_recorded() {
        // the mark of a store written before stage 3 has no `change`: it opens, with none recorded
        let mut data = mark().to_data();
        data.remove("model_revision");
        assert_eq!(StateMark::from_data(&data).unwrap().model_revision, 0);
        data.remove("change");
        assert_eq!(StateMark::from_data(&data).unwrap().change, None);
        let mut m = mark();
        m.change = Some("c-1".into());
        assert_eq!(StateMark::from_data(&m.to_data()).unwrap(), m);
        data.insert("change".into(), json!(7));
        assert!(
            StateMark::from_data(&data).is_err(),
            "a change id that is not text"
        );
    }

    #[test]
    fn a_mark_round_trips_with_and_without_a_stale_flag() {
        let mut m = mark();
        assert_eq!(StateMark::from_data(&m.to_data()).unwrap(), m);
        m.stale = Some(StateStale {
            at: "2026-11-20T11:00:00.000000Z".into(),
            reason: "a forwarded /metadata mutation: updateView".into(),
        });
        assert_eq!(StateMark::from_data(&m.to_data()).unwrap(), m);
    }

    #[test]
    fn a_form_that_is_not_a_mark_says_what_is_wrong() {
        let mut data = mark().to_data();
        data.insert("version".into(), json!(3));
        assert!(StateMark::from_data(&data).unwrap_err().contains("version"));
        let mut data = mark().to_data();
        data.remove("generation");
        assert!(StateMark::from_data(&data)
            .unwrap_err()
            .contains("generation"));
    }

    #[test]
    fn the_mark_of_a_state_of_format_1_is_read_as_format_1() {
        let mut data = mark().to_data();
        data.insert("version".into(), json!(1));
        data.remove("format");
        data.remove("revision");
        data.remove("view_rows");
        let m = StateMark::from_data(&data).unwrap();
        assert_eq!((m.format, m.revision, m.view_rows), (1, 0, 0));
        // a mark of version 2 must say its format
        let mut data = mark().to_data();
        data.remove("format");
        assert!(StateMark::from_data(&data).unwrap_err().contains("format"));
    }

    #[test]
    fn the_control_text_round_trips_and_a_bad_one_says_what() {
        let hashes = vec![
            ("view".to_string(), "t1".to_string()),
            ("viewField".into(), "t2".into()),
        ];
        let control = StoredControl {
            revision: 0,
            next_ord: 17,
            custom_application_id: Some("app".into()),
            field_group_order: vec![("v1".into(), vec!["g1".into(), "g2".into()])],
            named: vec!["v1".into()],
        };
        let (h, c) = control_from_text(&control_text(&hashes, &control)).unwrap();
        assert_eq!((h, c), (hashes, control));
        assert!(control_from_text("[]")
            .unwrap_err()
            .contains("not an object"));
        assert!(control_from_text("{\"hashes\": 1}")
            .unwrap_err()
            .contains("hashes"));
    }

    /// A store that answers every read with the same results (the five statements of `read_state`) and refuses every write.
    struct Canned(Vec<Value>);

    #[async_trait::async_trait]
    impl Store for Canned {
        async fn read(&self, _q: &str, _b: Bindings) -> Result<Vec<Value>, StoreError> {
            Ok(self.0.clone())
        }
        async fn apply(&self, _b: crate::WriteBatch) -> Result<crate::Applied, StoreError> {
            Err(StoreError::Unavailable("canned".into()))
        }
        async fn events_after(
            &self,
            _after: u64,
            _limit: usize,
        ) -> Result<Vec<crate::Event>, StoreError> {
            Err(StoreError::Unavailable("canned".into()))
        }
        async fn ensure_object(&self, _w: uuid::Uuid, _o: uuid::Uuid) -> Result<(), StoreError> {
            Err(StoreError::Unavailable("canned".into()))
        }
        async fn ensure_index(
            &self,
            _o: uuid::Uuid,
            _i: &crate::IndexSpec,
        ) -> Result<crate::IndexState, StoreError> {
            Err(StoreError::Unavailable("canned".into()))
        }
        async fn indexes(
            &self,
            _o: uuid::Uuid,
        ) -> Result<Vec<(crate::IndexSpec, crate::IndexState)>, StoreError> {
            Err(StoreError::Unavailable("canned".into()))
        }
        fn origin(&self) -> &str {
            "canned"
        }
    }

    /// What `read_state` reads for a state of one entity, one root, two view rows and a control: `damage` changes it first.
    fn stored_results(damage: impl Fn(&mut Vec<Value>)) -> Vec<Value> {
        let mut m = mark();
        m.view_rows = 2;
        m.entities = 1;
        m.roots = 1;
        let control = control_text(
            &[
                ("view".into(), "t1".into()),
                ("viewField".into(), "t2".into()),
            ],
            &StoredControl {
                revision: 3,
                next_ord: 2,
                custom_application_id: None,
                field_group_order: vec![],
                named: vec![],
            },
        );
        let mut results = vec![
            json!([{ "data": Value::Object(m.to_data()) }]),
            json!([{ "type_name": "Object", "entity_id": "o1", "doc": "{}" }]),
            json!([{ "field": "objects", "args": "{}", "top": "{}" }]),
            json!([
                { "kind": "view", "row_id": "v1", "ord": 0, "text": "{\"id\":\"v1\"}" },
                { "kind": "viewField", "row_id": "f1", "ord": 1, "text": "{\"id\":\"f1\"}" }
            ]),
            json!([{ "text": control }]),
        ];
        damage(&mut results);
        results
    }

    fn read_of(results: Vec<Value>) -> Result<(StateMark, StoredState), StoreError> {
        let rt = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();
        rt.block_on(read_state(&Canned(results)))
    }

    /// WP-064 stage 3, part K: a damaged state of the current format stops the start, by name - a missing control record, row counts
    /// that differ from the mark, a collection named twice among the hash tokens.
    #[test]
    fn a_damaged_state_stops_the_start_by_name() {
        read_of(stored_results(|_| {})).expect("the whole state reads");
        let refused = |damage: &dyn Fn(&mut Vec<Value>)| -> String {
            match read_of(stored_results(damage)) {
                Err(e) => e.to_string(),
                Ok(_) => panic!("a damaged state was read"),
            }
        };
        let e = refused(&|r| r[4] = json!([]));
        assert!(e.contains("control"), "{e}");
        let e = refused(&|r| r[3] = json!([r[3][0].clone()]));
        assert!(e.contains("view rows"), "{e}");
        let e = refused(&|r| r[1] = json!([]));
        assert!(e.contains("entities"), "{e}");
        let e = refused(&|r| r[2] = json!([]));
        assert!(e.contains("roots"), "{e}");
        let e = refused(&|r| {
            let twice = control_text(
                &[("view".into(), "t1".into()), ("view".into(), "t2".into())],
                &StoredControl::default(),
            );
            r[4] = json!([{ "text": twice }]);
        });
        assert!(e.contains("twice"), "{e}");
    }
}
