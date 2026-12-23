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

/// The release the checkout serves (`eck/REFERENCE_VERSION`): the tests read its contract files and its corpus.
pub fn release() -> String {
    fs::read_to_string(eck().join("REFERENCE_VERSION"))
        .unwrap()
        .trim()
        .to_string()
}

pub fn read_json(rel: &str) -> Value {
    let p = eck().join(rel);
    serde_json::from_str(&fs::read_to_string(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display())))
        .unwrap_or_else(|e| panic!("{}: {e}", p.display()))
}

pub fn schema() -> Schema {
    Schema::from_introspection(&read_json(&format!(
        "contract/{}/schema/metadata.json",
        release()
    )))
    .unwrap()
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
    let runs = read_json(&format!(
        "contract/{}/non-record-state/runs.json",
        release()
    ));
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
        let response = read_json(&format!("contract/{}/non-record-state/{file}", release()));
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
            "contract/{}/schema/full-selection/{query_file}",
            release()
        )))
        .unwrap();
        let (ingest_query, ingest_response) = match part {
            None => (query.clone(), response.clone()),
            Some(_) => {
                let scalars = read_json(&format!(
                    "contract/{}/non-record-state/{field}.part-scalars.key.json",
                    release()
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

/// The same with the frontend's own query of the objects, which the importer asks as well: it holds the object a relation points at.
#[allow(dead_code)]
pub fn normalise_with_objects(schema: &Schema, runs: &[Run]) -> (State, Vec<Conflict>) {
    let mut n = Normaliser::new(schema);
    for r in runs {
        n.ingest_response(&r.ingest_query, None, &r.variables, &r.ingest_response)
            .unwrap_or_else(|e| panic!("{} {}: {e}", r.field, r.variables));
    }
    let file = eck().join(format!("corpus/{}/01-navigation.jsonl", release()));
    let text = fs::read_to_string(file).unwrap();
    let line = text
        .lines()
        .find(|l| l.contains("\"operationName\":\"ObjectMetadataItems\""))
        .expect("the frontend's ObjectMetadataItems");
    let rec: Value = serde_json::from_str(line).unwrap();
    let body = &rec["request"]["body"];
    n.ingest_response(
        body["query"].as_str().unwrap(),
        Some("ObjectMetadataItems"),
        &body["variables"],
        &rec["response"]["body"],
    )
    .unwrap_or_else(|e| panic!("ObjectMetadataItems: {e}"));
    n.finish().unwrap_or_else(|e| panic!("normalise: {e}"))
}

/// The lists whose order is not contract (the supervisor's decision after WP-064 stage 2b-3b), compared as SETS of rows by id (each
/// row still compared as text): `got`'s rows are put in the order of `want`'s - a row with the id of one of `want`'s takes that row's
/// place, the rows no id pairs are paired in order - so that the two compare as text and a difference is a difference of a row. The
/// lists: a view's children (`viewFields`, `viewFilters`, `viewFilterGroups`, `viewSorts`, `viewGroups`, `viewFieldGroups` of an
/// object that is a view) and `FindMinimalMetadata.views` (`/data/minimalMetadata/views`). Every other list keeps its order.
/// Returns how many lists were compared as sets.
pub fn as_sets(got: &mut Value, want: &Value) -> usize {
    const CHILDREN: [&str; 6] = [
        "viewFields",
        "viewFilters",
        "viewFilterGroups",
        "viewSorts",
        "viewGroups",
        "viewFieldGroups",
    ];
    fn id(x: &Value) -> Option<&str> {
        x.get("id").and_then(Value::as_str)
    }
    fn align(got: &mut Vec<Value>, want: &[Value]) {
        let mut slots: Vec<Option<Value>> = vec![None; want.len()];
        let mut rest: Vec<Value> = Vec::new();
        for row in std::mem::take(got) {
            let place = id(&row).and_then(|i| {
                want.iter()
                    .enumerate()
                    .position(|(j, w)| id(w) == Some(i) && slots[j].is_none())
            });
            match place {
                Some(j) => slots[j] = Some(row),
                None => rest.push(row),
            }
        }
        let mut rest = rest.into_iter();
        for slot in slots.iter_mut().filter(|s| s.is_none()) {
            *slot = rest.next();
        }
        got.extend(slots.into_iter().flatten());
        got.extend(rest);
    }
    fn walk(got: &mut Value, want: &Value, n: &mut usize) {
        match (got, want) {
            (Value::Object(g), Value::Object(w)) => {
                let is_view = g.contains_key("objectMetadataId") && g.contains_key("type");
                for (k, gx) in g.iter_mut() {
                    let Some(wx) = w.get(k) else { continue };
                    if is_view && CHILDREN.contains(&k.as_str()) {
                        if let (Value::Array(gl), Value::Array(wl)) = (&mut *gx, wx) {
                            align(gl, wl);
                            *n += 1;
                        }
                    }
                    walk(gx, wx, n);
                }
            }
            (Value::Array(g), Value::Array(w)) => {
                for (gx, wx) in g.iter_mut().zip(w) {
                    walk(gx, wx, n);
                }
            }
            _ => {}
        }
    }
    let mut n = 0;
    if let (Some(Value::Array(g)), Some(Value::Array(w))) = (
        got.pointer_mut("/data/minimalMetadata/views"),
        want.pointer("/data/minimalMetadata/views"),
    ) {
        align(g, w);
        n += 1;
    }
    walk(got, want, &mut n);
    n
}

pub mod views;
