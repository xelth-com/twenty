//! The committed files the tests read: the schema snapshot, the data file, the full-selection
//! queries and the recorded answers of document 11.

#![allow(dead_code)]

use std::fs;
use std::path::PathBuf;

use crm_state::config::Config;
use crm_state::norm::{Conflict, Normaliser, State};
use crm_state::schema::Schema;
use serde_json::Value;

pub fn eck() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
}

pub fn read_json(rel: &str) -> Value {
    let p = eck().join(rel);
    serde_json::from_str(&fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display())))
        .unwrap_or_else(|e| panic!("{}: {e}", p.display()))
}

pub fn schema() -> Schema {
    Schema::from_introspection(&read_json("contract/v2.59.3/schema/metadata.json")).unwrap()
}

pub fn config() -> Config {
    Config::parse(&fs::read_to_string(eck().join("compat/workspace-state.json")).unwrap()).unwrap()
}

/// One recorded answer to a full-selection query to the API key.
pub struct Run {
    pub field: String,
    pub variables: Value,
    pub query: String,
    pub response: Value,
    /// What is normalised: the same, except that a part of a root asked in parts carries the entity's id (the form the
    /// importer sends: `crm_state::prune::with_root_identity`), in the query and in the answer.
    pub ingest_query: String,
    pub ingest_response: Value,
}

/// Every answer to the key, of the fields the data file imports.
pub fn runs(cfg: &Config) -> Vec<Run> {
    let runs = read_json("contract/v2.59.3/non-record-state/runs.json");
    let mut out = Vec::new();
    for r in runs["runs"].as_array().unwrap() {
        if r["asker"] != "key" {
            continue;
        }
        let field = r["field"].as_str().unwrap();
        if !cfg.root(field).is_some_and(|e| e.import) {
            continue;
        }
        let file = r["file"].as_str().unwrap();
        // a root asked in parts (WP-066: `currentWorkspace`): the answer of a part, with the query of that part
        let part = file
            .strip_prefix(&format!("{field}.part-"))
            .and_then(|rest| rest.split('.').next());
        let root = cfg.root(field).unwrap();
        match part {
            Some(p) if !root.parts.iter().any(|x| x == p) => continue,
            None if !root.parts.is_empty() => continue,
            _ => {}
        }
        let response = read_json(&format!("contract/v2.59.3/non-record-state/{file}"));
        if response.get("errors").is_some()
            || response["data"].get(field).is_none_or(Value::is_null) && r["variables"].is_null()
        {
            // answered to the key without data: not a run of the scope
            continue;
        }
        let query_file = match part {
            Some(p) => format!("{field}.part-{p}.graphql"),
            None => format!("{field}.graphql"),
        };
        let query = fs::read_to_string(eck().join(format!(
            "contract/v2.59.3/schema/full-selection/{query_file}"
        )))
        .unwrap();
        let (ingest_query, ingest_response) = match part {
            None => (query.clone(), response.clone()),
            Some(_) => {
                let scalars = read_json(&format!(
                    "contract/v2.59.3/non-record-state/{field}.part-scalars.key.json"
                ));
                let id = scalars["data"][field]["id"].clone();
                assert!(id.is_string(), "{field}: the scalars part has the id");
                let mut with_id = response.clone();
                if let Some(top) = with_id["data"][field].as_object_mut() {
                    top.insert("id".into(), id);
                }
                (
                    crm_state::prune::with_root_identity(&query, field).unwrap(),
                    with_id,
                )
            }
        };
        out.push(Run {
            field: field.to_string(),
            variables: r["variables"].clone(),
            query,
            response,
            ingest_query,
            ingest_response,
        });
    }
    out
}

pub fn normalise(schema: &Schema, runs: &[Run]) -> (State, Vec<Conflict>) {
    let mut n = Normaliser::new(schema);
    for r in runs {
        n.ingest_response(&r.ingest_query, None, &r.variables, &r.ingest_response)
            .unwrap_or_else(|e| panic!("{} {}: {e}", r.field, r.variables));
    }
    n.finish().unwrap_or_else(|e| panic!("normalise: {e}"))
}

pub mod views;
