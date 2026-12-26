//! The definitions document built from a state (WP-087), against the listing the state was made of.

use crate::common;

use std::fs;

use crm_state::definitions::MORPH_TAIL;
use crm_state::norm::{EntityKey, State};
use serde_json::{json, Value};

/// The state of the frontend's own listing of the objects and the committed answers for workspace and applications, with
/// the branches of the morph relations.
fn state() -> State {
    let mut state = listing_state();
    let (_, nodes) = expected(&recorded());
    state.add_morph_tails(&nodes).unwrap();
    state
}

fn listing_state() -> State {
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

/// The branches the heads name, in the form of `FIELDS_QUERY`. No recording holds them: what is not said by the head is
/// made up.
fn tails(objects: &[Value]) -> Vec<Value> {
    let mut out = Vec::new();
    for object in objects {
        for head in object["fieldsList"].as_array().unwrap() {
            for entry in head["morphRelations"].as_array().into_iter().flatten() {
                let id = &entry["sourceFieldMetadata"]["id"];
                out.push(json!({
                    "id": id, "universalIdentifier": id,
                    "name": format!("{}Branch{}", head["name"].as_str().unwrap(), out.len()),
                    "type": head["type"], "isNullable": true, "isUnique": false, "isActive": true,
                    "isSystem": head["isSystem"], "defaultValue": null, "options": null,
                    "settings": { "relationType": entry["type"], "onDelete": "CASCADE" },
                    "morphId": head["morphId"], "objectMetadataId": object["id"],
                    "relation": ids(entry, &["targetObjectMetadata", "targetFieldMetadata"]),
                    "morphRelations": null,
                }));
            }
        }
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
    fields.extend(tails(objects));
    fields.sort_by_key(|field| std::cmp::Reverse(field["id"].as_str().unwrap().to_owned()));
    (nodes, fields)
}

#[test]
fn the_document_is_the_recorded_listing() {
    let document = state().definitions_document().unwrap();
    let (objects, fields) = expected(&recorded());
    assert_eq!((objects.len(), fields.len()), (48, 862 + 82));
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
    document[list]
        .as_array()
        .unwrap()
        .iter()
        .map(|node| EntityKey {
            type_name: type_name.into(),
            id: node["id"].as_str().unwrap().into(),
        })
        .find(|key| state.entities.contains_key(key))
        .unwrap()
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

#[test]
fn a_branch_the_state_does_not_hold_and_one_no_head_names_are_refused() {
    let whole = state();
    let tail = whole
        .entities
        .keys()
        .find(|key| key.type_name == MORPH_TAIL)
        .unwrap()
        .clone();
    let mut gone = whole.clone();
    let node = gone.entities.remove(&tail).unwrap();
    assert!(refusal(&gone).contains(&format!("no {MORPH_TAIL} {}, a branch of", tail.id)));

    let mut stray = whole.clone();
    let key = EntityKey {
        type_name: MORPH_TAIL.into(),
        id: "stray".into(),
    };
    stray.entities.insert(key, node);
    assert!(refusal(&stray).contains("no morph relation names MorphTail stray"));

    let mut cut = whole.clone();
    cut.entities
        .get_mut(&tail)
        .unwrap()
        .remove("universalIdentifier");
    assert!(refusal(&cut).contains(&format!("{} has no `universalIdentifier`", tail.id)));
}

/// The nodes of the paged `fields` query are the listed fields and the branches, each once: anything else means the
/// reference moved between the two answers.
#[test]
fn the_paged_fields_must_be_the_listed_ones_and_the_branches() {
    let bare = listing_state();
    let (_, nodes) = expected(&recorded());
    let refused = |nodes: Vec<Value>| {
        let mut state = bare.clone();
        let said = state.add_morph_tails(&nodes).unwrap_err().to_string();
        assert_eq!(state.entities, bare.entities, "nothing is kept: {said}");
        said
    };
    let without =
        |id: &Value| -> Vec<Value> { nodes.iter().filter(|n| &n["id"] != id).cloned().collect() };
    let tail = &tails(&recorded())[0]["id"];
    let said = refused(without(tail));
    assert!(
        said.contains(&format!(
            "does not hold the field {}",
            tail.as_str().unwrap()
        )),
        "{said}"
    );
    let listed = &recorded()[0]["fieldsList"][0]["id"];
    assert!(refused(without(listed)).contains(listed.as_str().unwrap()));

    let mut more = nodes.clone();
    more.push(nodes[0].clone());
    assert!(refused(more).contains("twice"));

    let mut more = nodes.clone();
    let mut stray = nodes[0].clone();
    stray["id"] = json!("stray");
    more.push(stray);
    assert!(refused(more).contains("holds stray, which no object lists"));

    let mut state = bare.clone();
    assert_eq!(state.add_morph_tails(&nodes).unwrap(), 82);
}

/// Nothing refers to a branch, so the reader answers what it answered without them.
#[test]
fn a_branch_is_reached_by_no_reference() {
    let whole = state();
    for (key, doc) in &whole.entities {
        let text = State::entity_text(doc);
        assert!(!text.contains(MORPH_TAIL), "{} {}", key.type_name, key.id);
    }
    assert!(whole
        .roots
        .values()
        .all(|top| !top.to_string().contains(MORPH_TAIL)));
}
