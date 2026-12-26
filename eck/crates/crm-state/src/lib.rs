//! Workspace state - definitions, views, page layouts, navigation, applications - kept as a
//! **normalised copy of what the metadata API answers**, and the reading of it back into answers.
//!
//! The same view, layout or field turns up in many answers; stored answer by answer it would be
//! kept many times and drift apart at the first write. So an answer is walked with the schema
//! beside it: an object whose type has an `id` field and which carries an id is an *entity*, kept
//! once under (type name, id); where a field holds an entity, the stored value is a reference.
//! [`norm::Normaliser`] makes that copy and reports every disagreement between two sightings of one
//! entity (a [`norm::Conflict`]); [`reader::Reader`] walks a request's selection over it again, in
//! the order of the selection, or refuses by name. [`validate`] checks a request against the schema
//! snapshot first. [`config::Config`] is the data file (`eck/compat/workspace-state.json`) that says
//! which root fields are state, which forms of their arguments are served, and what is never
//! imported - each entry with its evidence.
//!
//! **Views are not entities.** A view and each of its six kinds of children is one flat row ([`viewstate`], the rows of
//! `crm-views`), kept once; the reader builds every answer about a view from that row, `MinimalMetadata.collectionHashes` is a
//! list of stored tokens, and [`norm::State::apply_effects`] is the one way a view write changes the state (WP-064 stage 2a).
//!
//! The navigation menu items are rows too, written the same way; what a reader is shown of them depends on who asks
//! ([`navigation`], WP-075).
//!
//! The crate does no I/O and does not link the database engine: the store, the importer and the
//! gateway (WP-062 stage 2) are the callers.

#![forbid(unsafe_code)]

pub mod config;
pub mod copies;
pub mod definitions;
pub mod edit;
pub mod locale;
pub mod navigation;
pub mod norm;
pub mod prune;
pub mod query;
pub mod reader;
pub mod schema;
pub mod validate;
mod viewimport;
pub mod viewstate;

use std::fmt;

use serde_json::Value;

/// A failure that is not a refusal: the snapshot, the data file or an answer is not what it must
/// be.
#[derive(Debug, thiserror::Error)]
pub enum StateError {
    #[error("schema snapshot: {0}")]
    Schema(String),
    #[error("data file: {0}")]
    Config(String),
    #[error("cannot normalise: {0}")]
    Ingest(String),
    #[error("stored state: {0}")]
    Stored(String),
}

/// A request, or a part of one, that is not served. `kind` groups refusals for counting
/// (`syntax`, `directive`, `alias`, `validation`, `root`, `argument-form`, `not-imported`, ...);
/// `message` names what was not supported, and is what the gateway puts into `eck_unsupported`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Refusal {
    pub kind: &'static str,
    pub message: String,
}

impl Refusal {
    pub fn new(kind: &'static str, message: impl Into<String>) -> Self {
        Refusal {
            kind,
            message: message.into(),
        }
    }
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.kind, self.message)
    }
}

impl std::error::Error for Refusal {}

/// JSON as compact text with the keys of every object in byte order: the one spelling of a value
/// that two equal values share. Used for the arguments of a root field and for stored text.
pub fn canonical(v: &Value) -> String {
    let mut out = String::new();
    write_canonical(v, &mut out);
    out
}

fn write_canonical(v: &Value, out: &mut String) {
    match v {
        Value::Object(m) => {
            let mut keys: Vec<&String> = m.keys().collect();
            keys.sort();
            out.push('{');
            for (i, k) in keys.into_iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                out.push_str(&Value::String(k.clone()).to_string());
                out.push(':');
                write_canonical(&m[k], out);
            }
            out.push('}');
        }
        Value::Array(a) => {
            out.push('[');
            for (i, x) in a.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                write_canonical(x, out);
            }
            out.push(']');
        }
        other => out.push_str(&other.to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn canonical_sorts_keys_at_every_level() {
        let v = json!({"b": [{"z": 1, "a": 2}], "a": null});
        assert_eq!(canonical(&v), r#"{"a":null,"b":[{"a":2,"z":1}]}"#);
    }
}
