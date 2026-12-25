//! The definitions document built from a state (WP-087 step 1), against the listing the state was made of.

mod common;

use std::collections::BTreeSet;
use std::fs;

use crm_state::norm::{EntityKey, State};
use serde_json::{json, Value};

/// The state of the frontend's own listing of the objects and the committed answers for workspace and applications.
fn state() -> State {
    let runs: Vec<_> = common::runs(&common::config())
        .into_iter()
        .filter(|r| {
            matches!(
                r.field.as_str(),
                "currentWorkspace" | "findManyApplications"
            )
        })
        .collect();
    common::normalise_with_objects(&common::schema(), &runs).0
}

/// The objects of the recorded `ObjectMetadataItems`, as answered.
fn recorded() -> Vec<Value> {
    let file = common::eck().join(format!("corpus/{}/01-navigation.jsonl", common::release()));
    let text = fs::read_to_string(file).unwrap();
    let line = text
        .lines()
        .find(|l| l.contains("\"operationName\":\"ObjectMetadataItems\""))
        .unwrap();
    let record: Value = serde_json::from_str(line).unwrap();
    record["response"]["body"]["data"]["objects"]["edges"]
        .as_array()
        .unwrap()
        .iter()
        .map(|edge| edge["node"].clone())
        .collect()
}

fn ids(value: &Value, ends: &[&str]) -> Value {
    if value.is_null() {
        return Value::Null;
    }
    let mut out = json!({ "type": value["type"] });
    for end in ends {
        out[*end] = json!({ "id": value[*end]["id"] });
    }
    out
}

/// What `OBJECTS_QUERY` and `FIELDS_QUERY` would have answered, cut out of the recorded listing.
fn expected(objects: &[Value]) -> (Vec<Value>, Vec<Value>) {
    let mut nodes = Vec::new();
    let mut fields = Vec::new();
    for object in objects {
        nodes.push(json!({
            "id": object["id"], "universalIdentifier": object["universalIdentifier"],
            "nameSingular": object["nameSingular"], "namePlural": object["namePlural"],
            "isActive": object["isActive"], "isSystem": object["isSystem"],
            "isRemote": object["isRemote"], "applicationId": object["applicationId"],
        }));
        for field in object["fieldsList"].as_array().unwrap() {
            let morph = match &field["morphRelations"] {
                Value::Array(entries) => entries
                    .iter()
                    .map(|entry| {
                        ids(
                            entry,
                            &[
                                "sourceFieldMetadata",
                                "targetObjectMetadata",
                                "targetFieldMetadata",
                            ],
                        )
                    })
                    .collect(),
                other => other.clone(),
            };
            fields.push(json!({
                "id": field["id"], "universalIdentifier": field["universalIdentifier"],
                "name": field["name"], "type": field["type"],
                "isNullable": field["isNullable"], "isUnique": field["isUnique"],
                "isActive": field["isActive"], "isSystem": field["isSystem"],
                "defaultValue": field["defaultValue"], "options": field["options"],
                "settings": field["settings"], "morphId": field["morphId"],
                "objectMetadataId": object["id"],
                "relation": ids(&field["relation"], &["targetObjectMetadata", "targetFieldMetadata"]),
                "morphRelations": morph,
            }));
        }
    }
    fields.sort_by_key(|field| std::cmp::Reverse(field["id"].as_str().unwrap().to_owned()));
    (nodes, fields)
}

#[test]
fn the_document_is_the_recorded_listing() {
    let document = state().definitions_document().unwrap();
    let (objects, fields) = expected(&recorded());
    assert_eq!((objects.len(), fields.len()), (48, 862));
    // as text: the order of the keys inside `options`, `settings` and `defaultValue` counts
    for (name, want) in [("objects", &objects), ("fields", &fields)] {
        let got = document[name].as_array().unwrap();
        assert_eq!(got.len(), want.len(), "{name}");
        for (got, want) in got.iter().zip(want) {
            assert_eq!(got.to_string(), want.to_string());
        }
    }

    let answered = |file: &str| {
        common::read_json(&format!(
            "contract/{}/non-record-state/{file}",
            common::release()
        ))
    };
    assert_eq!(
        document["workspaceId"],
        answered("currentWorkspace.part-scalars.key.json")["data"]["currentWorkspace"]["id"]
    );
    let applications = answered("findManyApplications.key.json");
    let want: Vec<Value> = applications["data"]["findManyApplications"]
        .as_array()
        .unwrap()
        .iter()
        .map(|a| json!({ "id": a["id"], "universalIdentifier": a["universalIdentifier"], "name": a["name"] }))
        .collect();
    assert!(!want.is_empty());
    assert_eq!(document["applications"], Value::Array(want));
}

fn first(state: &State, type_name: &str) -> EntityKey {
    let document = state.definitions_document().unwrap();
    let list = match type_name {
        "Object" => "objects",
        "Field" => "fields",
        _ => "applications",
    };
    EntityKey {
        type_name: type_name.into(),
        id: document[list][0]["id"].as_str().unwrap().into(),
    }
}

fn refusal(state: &State) -> String {
    state.definitions_document().unwrap_err().to_string()
}

#[test]
fn a_key_that_is_missing_or_not_one_value_is_named_with_its_entity() {
    let whole = state();
    for (type_name, key) in [
        ("Object", "nameSingular"),
        ("Object", "applicationId"),
        ("Object", "fieldsList"),
        ("Field", "settings"),
        ("Field", "relation"),
        ("Field", "morphRelations"),
        ("Application", "universalIdentifier"),
    ] {
        let entity = first(&whole, type_name);
        let mut broken = whole.clone();
        broken.entities.get_mut(&entity).unwrap().remove(key);
        let said = refusal(&broken);
        assert!(
            said.contains(&format!("{type_name} {} has no `{key}`", entity.id)),
            "{said}"
        );
        let mut torn = whole.clone();
        torn.entities.get_mut(&entity).unwrap().insert(
            key.into(),
            json!({ "$variants": [{ "paths": ["a"], "value": 1 }, { "paths": ["b"], "value": 2 }] }),
        );
        let said = refusal(&torn);
        assert!(
            said.contains(&entity.id) && said.contains(&format!("more than one value for `{key}`")),
            "{said}"
        );
    }
}

#[test]
fn what_does_not_hang_together_is_refused() {
    let whole = state();
    let field = first(&whole, "Field");

    let mut gone = whole.clone();
    gone.entities.remove(&field);
    assert!(refusal(&gone).contains(&format!("the state has no Field {}", field.id)));

    let mut moved = whole.clone();
    moved
        .entities
        .get_mut(&field)
        .unwrap()
        .insert("objectMetadataId".into(), json!("another object"));
    assert!(refusal(&moved).contains("names another `objectMetadataId`"));

    let mut paged = whole.clone();
    for (key, top) in &mut paged.roots {
        if key.field == "objects" {
            top["pageInfo"]["hasNextPage"] = json!(true);
        }
    }
    assert!(refusal(&paged).contains("is not complete"));

    let mut unlisted = whole.clone();
    unlisted.roots.retain(|key, _| key.field != "objects");
    assert!(refusal(&unlisted).contains("no root `objects`"));
}

/// Step 1 leaves the tails out; every head says which they are, and none is among the listed fields.
#[test]
fn the_tails_are_named_by_the_heads_and_are_not_in_the_document() {
    let document = state().definitions_document().unwrap();
    let fields = document["fields"].as_array().unwrap();
    let listed: BTreeSet<&str> = fields.iter().filter_map(|f| f["id"].as_str()).collect();
    let named: BTreeSet<&str> = fields
        .iter()
        .filter_map(|f| f["morphRelations"].as_array())
        .flatten()
        .filter_map(|entry| entry["sourceFieldMetadata"]["id"].as_str())
        .collect();
    assert_eq!(named.len(), 82);
    assert!(named.is_disjoint(&listed));
}
