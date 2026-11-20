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
//! Read back with [`read_state_mark`] and [`read_state_rows`], ordinary [`Store::read`]s.

use serde_json::{json, Value};

use crate::{Bindings, Data, Store, StoreError};

/// The version of the mark's JSON form.
pub const STATE_MARK_VERSION: u64 = 1;

/// What an import hands to [`Store::replace_state`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StateImport {
    /// (type name, id, document text).
    pub entities: Vec<(String, String, String)>,
    /// (root field, canonical arguments, top text).
    pub roots: Vec<(String, String, String)>,
    /// The reference the state was read from, e.g. `Twenty v2.59.3`.
    pub reference: String,
    /// The origin (scheme, host, port) of the source's URL, never its path.
    pub source: String,
    /// The instant of the import, `2026-11-20T10:00:00.000000Z`.
    pub at: String,
    /// What was left out of the import (a field, a root), as short sentences.
    pub left_out: Vec<String>,
}

/// What a replacement changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct StateWritten {
    pub created: usize,
    pub updated: usize,
    pub removed: usize,
    pub unchanged: usize,
    /// The events written (entities and roots), `first_seq` to `last_seq`; 0 when there were none.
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
}

impl StateMark {
    pub fn to_data(&self) -> Data {
        let Value::Object(map) = json!({
            "version": STATE_MARK_VERSION,
            "generation": self.generation,
            "reference": self.reference,
            "source": self.source,
            "at": self.at,
            "entities": self.entities,
            "roots": self.roots,
            "left_out": self.left_out,
            "stale": self.stale.as_ref().map(|s| json!({"at": s.at, "reason": s.reason})),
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
        let version = data.get("version").and_then(Value::as_u64);
        if version != Some(STATE_MARK_VERSION) {
            return Err(format!(
                "the state mark has version {version:?}; this code reads version {STATE_MARK_VERSION}"
            ));
        }
        let left_out = match data.get("left_out") {
            None | Some(Value::Null) => Vec::new(),
            Some(Value::Array(items)) => items
                .iter()
                .map(|i| {
                    i.as_str()
                        .map(str::to_owned)
                        .ok_or_else(|| "the state mark's `left_out` holds a non-text".to_string())
                })
                .collect::<Result<Vec<_>, _>>()?,
            Some(_) => return Err("the state mark's `left_out` is not a list".into()),
        };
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
        Ok(StateMark {
            generation: text("generation")?,
            reference: text("reference")?,
            source: text("source")?,
            at: text("at")?,
            entities: count("entities")?,
            roots: count("roots")?,
            left_out,
            stale,
        })
    }
}

/// The state mark of a store, or `None` when it holds no imported state.
pub async fn read_state_mark(store: &dyn Store) -> Result<Option<StateMark>, StoreError> {
    let results = store
        .read("SELECT data FROM crm_state_mark:current", Bindings::new())
        .await?;
    let Some(row) = results
        .first()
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

/// Every stored entity as (type, id, text) and every root as (field, canonical arguments, text).
pub async fn read_state_rows(
    store: &dyn Store,
) -> Result<(Vec<(String, String, String)>, Vec<(String, String, String)>), StoreError> {
    let results = store
        .read(
            "SELECT type_name, entity_id, doc FROM crm_state_entity ORDER BY type_name, entity_id; \
             SELECT field, args, top FROM crm_state_root ORDER BY field, args",
            Bindings::new(),
        )
        .await?;
    let rows = |index: usize,
                names: [&str; 3]|
     -> Result<Vec<(String, String, String)>, StoreError> {
        let mut out = Vec::new();
        for row in results
            .get(index)
            .and_then(Value::as_array)
            .map(Vec::as_slice)
            .unwrap_or_default()
        {
            let get = |name: &str| -> Result<String, StoreError> {
                row.get(name)
                    .and_then(Value::as_str)
                    .map(str::to_owned)
                    .ok_or_else(|| {
                        StoreError::Unavailable(format!("a stored state row has no text `{name}`"))
                    })
            };
            out.push((get(names[0])?, get(names[1])?, get(names[2])?));
        }
        Ok(out)
    };
    Ok((
        rows(0, ["type_name", "entity_id", "doc"])?,
        rows(1, ["field", "args", "top"])?,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mark() -> StateMark {
        StateMark {
            generation: "g1".into(),
            reference: "Twenty v2.59.3".into(),
            source: "http://127.0.0.1:3411".into(),
            at: "2026-11-20T10:00:00.000000Z".into(),
            entities: 4685,
            roots: 91,
            left_out: vec!["Webhook.secret".into()],
            stale: None,
        }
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
        data.insert("version".into(), json!(2));
        assert!(StateMark::from_data(&data).unwrap_err().contains("version"));
        let mut data = mark().to_data();
        data.remove("generation");
        assert!(StateMark::from_data(&data)
            .unwrap_err()
            .contains("generation"));
    }
}
