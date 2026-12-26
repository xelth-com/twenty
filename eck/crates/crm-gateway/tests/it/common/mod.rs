//! A stored workspace state that holds the definitions a test wrote down: a gateway takes its model from the state (WP-087).

#![allow(dead_code)]

use std::collections::BTreeSet;

use crm_core::order::TextOrder;
use crm_gateway::snapshot::{ModelConfig, Models};
use crm_perm::{Computed, ObjectPermissions};
use crm_state::config::Config as StateConfig;
use crm_state::definitions::MORPH_TAIL;
use crm_state::norm::{EntityKey, RootKey, State};
use crm_store::{ImportMark, MarkedObject, StandaloneStore, StateImport, Store, IMPORT_FORMAT};
use serde_json::{json, Map, Value};

fn reference(type_name: &str, id: &Value) -> Value {
    json!({ "$ref": type_name, "id": id })
}

fn put(state: &mut State, type_name: &str, node: Value) {
    let Value::Object(doc) = node else {
        panic!("a {type_name} that is no object: {node}")
    };
    let key = EntityKey {
        type_name: type_name.into(),
        id: doc["id"].as_str().unwrap().into(),
    };
    state.entities.insert(key, doc);
}

fn root(state: &mut State, field: &str, args: Value, top: Value) {
    let key = RootKey {
        field: field.into(),
        args: crm_state::canonical(&args),
    };
    state.roots.entry(key).or_insert(top);
}

/// `{id, ...}` at the ends of a relation become references, as the importer stores them.
fn relation(value: &Value) -> Value {
    let Value::Object(ends) = value else {
        return Value::Null;
    };
    let ends = ends.iter().map(|(key, end)| {
        let end = match key.as_str() {
            "type" => end.clone(),
            "targetObjectMetadata" => reference("Object", &end["id"]),
            _ => reference("Field", &end["id"]),
        };
        (key.clone(), end)
    });
    Value::Object(Map::from_iter(ends))
}

/// Adds `definitions` (the form of `definitions.json`, every key of it) and what else the gateway asks of an object: no index, no
/// timeline activity type, and nothing searchable or named unless the definitions say so.
pub fn add_definitions(state: &mut State, definitions: &Value) {
    let list = |key: &str| definitions[key].as_array().unwrap().clone();
    let fields = list("fields");
    let tails: BTreeSet<&str> = fields
        .iter()
        .filter_map(|field| field["morphRelations"].as_array())
        .flatten()
        .filter_map(|entry| entry["sourceFieldMetadata"]["id"].as_str())
        .collect();
    let is_tail = |field: &Value| tails.contains(field["id"].as_str().unwrap());
    let mut edges = Vec::new();
    for mut object in list("objects") {
        let own: Vec<Value> = fields
            .iter()
            .filter(|field| field["objectMetadataId"] == object["id"] && !is_tail(field))
            .map(|field| reference("Field", &field["id"]))
            .collect();
        edges.push(json!({ "node": reference("Object", &object["id"]) }));
        object["labelSingular"] = object["nameSingular"].clone();
        object["labelPlural"] = object["namePlural"].clone();
        object["fieldsList"] = Value::Array(own);
        object["isAuditLogged"] = json!(true);
        for (key, unless_said) in [
            ("isSearchable", json!(false)),
            ("labelIdentifierFieldMetadataId", Value::Null),
            ("searchFieldMetadataList", json!([])),
        ] {
            if object[key].is_null() {
                object[key] = unless_said;
            }
        }
        for searched in object["searchFieldMetadataList"].as_array_mut().unwrap() {
            let found = reference("SearchField", &searched["id"]);
            put(state, "SearchField", std::mem::replace(searched, found));
        }
        object["imageIdentifierFieldMetadataId"] = Value::Null;
        object["indexMetadataList"] = json!([]);
        put(state, "Object", object);
    }
    for field in &fields {
        if is_tail(field) {
            put(state, MORPH_TAIL, field.clone());
            continue;
        }
        let mut stored = field.clone();
        stored["relation"] = relation(&field["relation"]);
        if let Some(entries) = field["morphRelations"].as_array() {
            stored["morphRelations"] = entries.iter().map(relation).collect();
        }
        stored["isAuditLogged"] = json!(true);
        stored["formula"] = Value::Null;
        put(state, "Field", stored);
    }
    let applications = list("applications");
    let listed = applications
        .iter()
        .map(|application| reference("Application", &application["id"]))
        .collect();
    for application in applications {
        put(state, "Application", application);
    }
    put(
        state,
        "Workspace",
        json!({ "id": definitions["workspaceId"], "featureFlags": [] }),
    );
    root(
        state,
        "objects",
        json!({ "paging": { "first": 1000 } }),
        json!({ "edges": edges, "pageInfo": { "hasNextPage": false } }),
    );
    root(state, "findManyApplications", json!({}), listed);
    root(
        state,
        "currentWorkspace",
        json!({}),
        reference("Workspace", &definitions["workspaceId"]),
    );
    root(state, "timelineActivityTypes", json!({}), json!([]));
}

pub fn state_of(definitions: &Value) -> State {
    let mut state = State::default();
    add_definitions(&mut state, definitions);
    state
}

pub fn import_of(state: &State) -> StateImport {
    let config = include_str!("../../../../../compat/workspace-state.json");
    StateImport::from_stored(
        state.to_stored(),
        StateConfig::parse(config).unwrap().reference,
        "http://127.0.0.1:3411".into(),
        "2026-11-20T10:00:00.000000Z".into(),
        Vec::new(),
    )
}

/// The import mark of a store that holds every object of `definitions`.
pub fn mark_of(definitions: &Value) -> ImportMark {
    let id = |value: &Value| value.as_str().unwrap().parse().unwrap();
    ImportMark {
        workspace: id(&definitions["workspaceId"]),
        source: "http://127.0.0.1:3411".into(),
        at: "2026-11-20T10:00:00.000000Z".into(),
        objects: definitions["objects"]
            .as_array()
            .unwrap()
            .iter()
            .map(|object| MarkedObject {
                id: id(&object["id"]),
                name: object["nameSingular"].as_str().unwrap().into(),
                records: 0,
                withheld: Vec::new(),
            })
            .collect(),
        viewer_scoped: Vec::new(),
        format: IMPORT_FORMAT,
    }
}

/// Makes a store one a gateway can serve `definitions` from.
pub async fn hold_model(store: &StandaloneStore, definitions: &Value) {
    store.set_import_mark(&mark_of(definitions)).await.unwrap();
    store
        .replace_state(import_of(&state_of(definitions)))
        .await
        .unwrap();
}

/// The configuration of a model that serves `objects`.
pub fn serving(objects: &[&str]) -> ModelConfig {
    let objects = objects.iter().map(|name| name.to_string()).collect();
    ModelConfig::new(
        Some(objects),
        TextOrder::Refuse,
        std::path::Path::new("memory"),
    )
}

/// Everything allowed on every object of `definitions`.
pub fn everything(definitions: &Value, permission_flags: Vec<String>) -> Computed {
    Computed {
        permission_flags,
        objects: definitions["objects"]
            .as_array()
            .unwrap()
            .iter()
            .map(|object| ObjectPermissions {
                object_id: object["id"].as_str().unwrap().into(),
                can_create: true,
                can_read: true,
                can_read_some: true,
                can_update: true,
                can_soft_delete: true,
                can_destroy: true,
                unreadable_fields: Vec::new(),
                uneditable_fields: Vec::new(),
                rule: None,
            })
            .collect(),
    }
}

/// A model of no object, for tests of the state alone.
pub fn no_model() -> Models {
    let workspace = crm_core::metadata::WorkspaceMetadata::new(uuid::Uuid::nil(), Vec::new());
    let model =
        crm_gateway::snapshot::WorkspaceSnapshot::from_parts(workspace, &[], TextOrder::Refuse);
    Models::Given(std::sync::Arc::new(model.unwrap()))
}
