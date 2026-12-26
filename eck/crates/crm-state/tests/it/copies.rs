//! Whether a state agrees with itself (WP-087, 3.2, check 6): the recorded one does, and one with a copy forgotten does not.

use crate::common;

use std::collections::BTreeSet;

use crm_state::copies::{first_page, NO_ROOT};
use crm_state::definitions::MORPH_TAIL;
use crm_state::norm::{EntityKey, RootKey, State};
use serde_json::{json, Map, Value};

/// Every committed answer with the frontend's listing of the objects. No recording holds the branches of the morph relations: they get
/// the names the listing calls them by.
fn recorded() -> State {
    let runs = common::runs(&common::config());
    let (mut state, _) = common::normalise_with_objects(&common::schema(), &runs);
    let mut tails = Vec::new();
    for (key, doc) in &state.entities {
        let entries = doc.get("morphRelations").and_then(Value::as_array);
        for entry in entries.into_iter().flatten() {
            assert_eq!(key.type_name, "Field");
            let id = entry["sourceFieldMetadata"]["id"].as_str().unwrap();
            let tail = state.entity("Field", id).unwrap().clone();
            tails.push((key_of(MORPH_TAIL, id), tail));
        }
    }
    assert!(!tails.is_empty());
    state.entities.extend(tails);
    state
}

fn key_of(type_name: &str, id: &str) -> EntityKey {
    EntityKey {
        type_name: type_name.into(),
        id: id.into(),
    }
}

/// The first entity of a type that fits.
fn one<'s>(
    state: &'s mut State,
    type_name: &str,
    fits: impl Fn(&Map<String, Value>) -> bool,
) -> &'s mut Map<String, Value> {
    let found = state
        .entities
        .iter_mut()
        .find(|(key, doc)| key.type_name == type_name && fits(doc));
    found.unwrap_or_else(|| panic!("a {type_name}")).1
}

fn root<'s>(state: &'s mut State, field: &str, args: &str) -> &'s mut Value {
    let key = RootKey {
        field: field.into(),
        args: args.into(),
    };
    state.roots.get_mut(&key).unwrap()
}

/// The first stored root of a field asked by an id.
fn root_by_id<'s>(state: &'s mut State, field: &str) -> &'s mut Value {
    let found = state.roots.iter_mut().find(|(key, _)| key.field == field);
    found.unwrap_or_else(|| panic!("{field}")).1
}

fn is_full(list: Option<&Value>) -> bool {
    list.and_then(Value::as_array)
        .is_some_and(|list| !list.is_empty())
}

/// The first full list `list` of a `parent`: as the value, or in one of its variants (`getApiKeyRoles` says null for what a role lists).
fn full_list<'s>(state: &'s mut State, parent: &str, list: &str) -> &'s mut Value {
    let of_parent = state
        .entities
        .iter_mut()
        .filter(|(key, _)| key.type_name == parent);
    for value in of_parent.filter_map(|(_, doc)| doc.get_mut(list)) {
        if is_full(Some(value)) {
            return value;
        }
        if value.get("$variants").is_some() {
            let variants = value["$variants"].as_array_mut().unwrap();
            let full = variants.iter_mut().find(|v| is_full(v.get("value")));
            if let Some(full) = full {
                return &mut full["value"];
            }
        }
    }
    panic!("a {parent} with {list}")
}

fn shorten(list: &mut Value) {
    list.as_array_mut().unwrap().pop().unwrap();
}

/// What a change of the recorded state breaks: every new flaw as text.
fn broken(state: &State, change: impl FnOnce(&mut State)) -> Vec<String> {
    let config = common::config();
    let before = state.flaws(&config);
    let mut after = state.clone();
    change(&mut after);
    let flaws = after.flaws(&config);
    flaws.difference(&before).map(ToString::to_string).collect()
}

fn says(flaws: &[String], place: &str, why: &str) {
    assert!(
        flaws.iter().any(|f| f.contains(place) && f.contains(why)),
        "{place}, {why}: {flaws:#?}"
    );
}

#[test]
fn the_recorded_state_agrees_with_itself() {
    let state = recorded();
    let flaws = state.flaws(&common::config());
    let other: Vec<String> = flaws
        .iter()
        .filter(|flaw| flaw.why != NO_ROOT)
        .map(ToString::to_string)
        .collect();
    assert!(other.is_empty(), "{other:#?}");
    // three ids of a type were recorded, an import asks for all
    let places: BTreeSet<&str> = flaws.iter().map(|flaw| flaw.place.as_str()).collect();
    assert!(places.contains("getPageLayout"), "{places:?}");
}

#[test]
fn what_is_taken_out_of_a_list_is_found() {
    let state = recorded();
    for (parent, list) in [
        ("Object", "fieldsList"),
        ("Object", "indexMetadataList"),
        ("Object", "searchFieldMetadataList"),
        ("Index", "indexFieldMetadataList"),
        ("PageLayout", "tabs"),
        ("PageLayoutTab", "widgets"),
        ("Role", "fieldPermissions"),
        ("Role", "permissionFlags"),
    ] {
        let flaws = broken(&state, |state| {
            shorten(full_list(state, parent, list));
        });
        says(&flaws, &format!("{parent}.{list}"), "not listed");
    }
    for (field, args, at) in [
        ("objects", r#"{"paging":{"first":1000}}"#, "/edges"),
        ("minimalMetadata", "{}", "/objectMetadataItems"),
        ("getPageLayouts", "{}", ""),
        ("commandMenuItems", "{}", ""),
        ("getRoles", "{}", ""),
    ] {
        let flaws = broken(&state, |state| {
            shorten(root(state, field, args).pointer_mut(at).unwrap());
        });
        says(&flaws, field, "not listed");
    }
    for list in ["objects", "commandMenuItems"] {
        let flaws = broken(&state, |state| {
            shorten(&mut one(state, "Application", |doc| is_full(doc.get(list)))[list]);
        });
        says(&flaws, &format!(".{list}"), "the application's own");
    }
    let flaws = broken(&state, |state| {
        let full = |doc: &Map<String, Value>| is_full(doc["content"].get("fields"));
        shorten(&mut one(state, "Application", full)["content"]["fields"]);
    });
    says(&flaws, "Application.content", "not listed");
}

#[test]
fn what_is_gone_and_still_named_is_found() {
    let state = recorded();
    for (type_name, place) in [
        ("Object", "objects("),
        ("Object", ".content.objects"),
        ("Object", ".objectMetadataId"),
        ("Field", ".fieldsList"),
        ("Field", ".fieldMetadataId"),
        ("Index", ".indexMetadataList"),
        ("IndexField", ".indexFieldMetadataList"),
        ("SearchField", ".searchFieldMetadataList"),
        ("PageLayout", "getPageLayout("),
        ("PageLayout", ".pageLayoutId"),
        ("PageLayoutTab", ".pageLayoutTabId"),
        ("PageLayoutWidget", ".widgets"),
        ("CommandMenuItem", "commandMenuItem("),
        ("Role", "getRole("),
        ("MinimalObjectMetadata", "minimalMetadata("),
        (MORPH_TAIL, ".morphRelations"),
    ] {
        let flaws = broken(&state, |state| {
            state.entities.retain(|key, _| key.type_name != type_name);
        });
        says(&flaws, place, "not stored");
    }
}

#[test]
fn a_copy_that_says_something_else_is_found() {
    let state = recorded();
    let is_listed = |doc: &Map<String, Value>| doc.contains_key("objectMetadataId");

    let flaws = broken(&state, |state| {
        one(state, "Object", |doc| doc["isSystem"] == false)["labelPlural"] = json!("Omegas");
    });
    says(&flaws, ".labelPlural", "the copy says something else");
    says(&flaws, "`label`", "the line says something else");
    let flaws = broken(&state, |state| {
        one(state, "Field", |doc| is_full(doc.get("morphRelations")))["name"] = json!("omega");
    });
    says(
        &flaws,
        MORPH_TAIL,
        "not the id of the branch and the name of its head",
    );
    let flaws = broken(&state, |state| {
        one(state, "Field", is_listed)["objectMetadataId"] = json!("another");
    });
    says(&flaws, ".fieldsList", "names another parent");

    for key in ["fields", "indexMetadatas"] {
        let flaws = broken(&state, |state| {
            let filled = |doc: &Map<String, Value>| is_full(doc[key].get("edges"));
            shorten(&mut one(state, "Object", filled)[key]["edges"]);
        });
        says(&flaws, &format!(".{key}"), "the first ten by id");
    }
    for field in ["fields", "objects"] {
        let flaws = broken(&state, |state| {
            shorten(&mut root(state, field, "{}")["edges"]);
        });
        says(&flaws, &format!("{field}({{}})"), "the first ten by id");
    }
    let flaws = broken(&state, |state| {
        one(state, "Field", |doc| doc.contains_key("object")).remove("object");
    });
    says(&flaws, ".object", "does not say its object");

    for field in ["getPageLayoutTabs", "getPageLayoutWidgets"] {
        let flaws = broken(&state, |state| {
            *root_by_id(state, field) = json!([{ "$ref": "Role", "id": "none" }]);
        });
        says(&flaws, field, "the root says something else");
    }
}

#[test]
fn a_page_is_the_first_ten_by_id_descending() {
    let ids: Vec<String> = (10..21).map(|n| format!("id {n}")).collect();
    let page = first_page("Field", ids.iter().map(String::as_str));
    let edges = page["edges"].as_array().unwrap();
    assert_eq!(edges.len(), 10);
    assert_eq!(edges[0]["node"], json!({ "$ref": "Field", "id": "id 20" }));
    assert_eq!(edges[0]["cursor"], "eyJpZCI6ImlkIDIwIn0=");
    assert_eq!(page["pageInfo"]["hasNextPage"], true);
    assert_eq!(page["pageInfo"]["startCursor"], edges[0]["cursor"]);
    assert_eq!(page["pageInfo"]["endCursor"], edges[9]["cursor"]);

    let none = first_page("Field", []);
    assert_eq!(
        none,
        json!({ "pageInfo": { "hasNextPage": false, "hasPreviousPage": false, "startCursor": null, "endCursor": null }, "edges": [] })
    );
}
