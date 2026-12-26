//! WP-031 fixture tests F1 and F2: the stored document against what the
//! reference answered (`eck/contract/v2.59.3/field-types/`).
//!
//! The `eckProbe` object is built from the recorded metadata
//! (`030-metadata-fields-eckProbe-after.json`), not copied by hand.

use crm_core::document::{canonicalize, empty_document, present, stored_keys, Data};
use crm_core::metadata::{
    join_column_name, FieldMetadata, FieldType, ObjectMetadata, RelationInfo, RelationType,
};
use serde_json::{Map, Value};
use std::collections::BTreeSet;
use uuid::Uuid;

const FIELDS_030: &str = include_str!(
    "../../../../contract/v2.59.3/field-types/030-metadata-fields-eckProbe-after.json"
);
/// Shown by `present` and not in the recordings: `blocknote` (GraphQL offers `markdown` and `tiptap`) and the
/// parts that came with v2.74.0 (the recordings are of v2.59.3).
const NOT_RECORDED: [&str; 4] = [
    "$.fEmails.categories",
    "$.fPhones.primaryPhoneCategory",
    "$.fRichText.blocknote",
    "$.fRichText.files",
];
const UNSET_041: &str =
    include_str!("../../../../contract/v2.59.3/field-types/041-create-unset.json");
const TYPICAL_042: &str =
    include_str!("../../../../contract/v2.59.3/field-types/042-create-typical.json");

fn parse(text: &str) -> Value {
    serde_json::from_str(text).expect("fixture is JSON")
}

/// The record a `createEckProbe` answer holds.
fn created_record(fixture: &str) -> Map<String, Value> {
    parse(fixture)["response"]["data"]["createEckProbe"]
        .as_object()
        .expect("answer has createEckProbe")
        .clone()
}

/// `eckProbe`, from the recorded field list. The metadata API does not give
/// a field's universal identifier or morph id, so a morph relation is taken
/// to be the head when it carries no `joinColumnName` (the head is the one
/// morph field that has no column), and a many-to-one morph relation
/// otherwise; its join column is checked against the recorded one.
fn eck_probe() -> ObjectMetadata {
    let fixture = parse(FIELDS_030);
    let edges = fixture["response"]["data"]["fields"]["edges"]
        .as_array()
        .expect("edges");
    let mut fields = Vec::new();
    for edge in edges {
        let node = &edge["node"];
        let name = node["name"].as_str().expect("name").to_string();
        let field_type = FieldType::from_upstream(node["type"].as_str().expect("type"));
        let settings = &node["settings"];
        let relation = if field_type.is_relation() {
            let relation_type = match settings["relationType"].as_str() {
                Some("MANY_TO_ONE") => Some(RelationType::ManyToOne),
                Some("ONE_TO_MANY") => Some(RelationType::OneToMany),
                _ => None,
            };
            let recorded_column = settings["joinColumnName"].as_str();
            let is_head = field_type == FieldType::MorphRelation && recorded_column.is_none();
            if let Some(column) = recorded_column {
                assert_eq!(
                    join_column_name(&name),
                    column,
                    "the model's join column of {} against the recorded one",
                    name
                );
            }
            Some(RelationInfo {
                relation_type,
                target_object_id: None,
                target_field_id: None,
                morph_id: (field_type == FieldType::MorphRelation).then(|| {
                    if is_head {
                        format!("{}-universal", name)
                    } else {
                        "some-other-morph-id".to_string()
                    }
                }),
            })
        } else {
            None
        };
        fields.push(FieldMetadata {
            id: Uuid::parse_str(node["id"].as_str().expect("id")).expect("uuid"),
            universal_identifier: format!("{}-universal", name),
            name,
            field_type,
            is_nullable: node["isNullable"].as_bool().unwrap_or(true),
            is_active: node["isActive"].as_bool().unwrap_or(true),
            default_value: None,
            options: None,
            settings: None,
            relation,
        });
    }
    ObjectMetadata {
        id: Uuid::from_u128(1),
        name_singular: "eckProbe".to_string(),
        name_plural: "eckProbes".to_string(),
        is_active: true,
        is_system: false,
        is_standard_app: false,
        node_owned: false,
        fields,
    }
}

/// The first path at which `actual` differs from `expected`, comparing
/// only the object keys `expected` contains (a composite shown through
/// GraphQL has fewer parts than are stored). The paths of the keys `actual`
/// has and `expected` has not are pushed to `left_out`.
fn first_diff(
    path: &str,
    expected: &Value,
    actual: &Value,
    left_out: &mut Vec<String>,
) -> Option<String> {
    match (expected, actual) {
        (Value::Object(e), Value::Object(a)) => {
            for (key, expected_value) in e {
                let child = format!("{}.{}", path, key);
                match a.get(key) {
                    None => return Some(format!("{}: missing in actual", child)),
                    Some(actual_value) => {
                        if let Some(diff) =
                            first_diff(&child, expected_value, actual_value, left_out)
                        {
                            return Some(diff);
                        }
                    }
                }
            }
            for key in a.keys() {
                if !e.contains_key(key) {
                    left_out.push(format!("{}.{}", path, key));
                }
            }
            None
        }
        (Value::Array(e), Value::Array(a)) => {
            if e.len() != a.len() {
                return Some(format!(
                    "{}: array length {} against {}",
                    path,
                    e.len(),
                    a.len()
                ));
            }
            for (index, (expected_item, actual_item)) in e.iter().zip(a).enumerate() {
                let child = format!("{}[{}]", path, index);
                if let Some(diff) = first_diff(&child, expected_item, actual_item, left_out) {
                    return Some(diff);
                }
            }
            None
        }
        _ if expected == actual => None,
        _ => Some(format!(
            "{}: expected {} but got {}",
            path, expected, actual
        )),
    }
}

#[test]
fn eck_probe_is_built_from_the_recorded_fields() {
    let object = eck_probe();
    assert_eq!(object.fields.len(), 37);
    let keys = stored_keys(&object);
    // The relation, the morph relation's join column and the fields the
    // data key table says have no key.
    assert!(keys.contains(&"fRelationId".to_string()));
    assert!(keys.contains(&"fMorphRelationCompanyId".to_string()));
    for none in [
        "fMorphRelation",
        "searchVector",
        "attachments",
        "taskTargets",
        "noteTargets",
        "timelineActivities",
        "agentChatThreadTargets",
    ] {
        assert!(!keys.contains(&none.to_string()), "{} has a key", none);
    }
}

/// F1: `present(empty_document)` is the `unset` answer, except for what the
/// server fills at creation, the search vector and the relation objects.
#[test]
fn f1_present_of_the_empty_document_is_the_unset_answer() {
    let object = eck_probe();
    let recorded = created_record(UNSET_041);
    let shown = present(&object, &empty_document(&object));

    let skipped = [
        "id",
        "createdAt",
        "updatedAt",
        "position",
        "createdBy",
        "updatedBy",
        "fActor",
        "searchVector",
        "fRelation",
        "fMorphRelationCompany",
    ];
    let strip = |map: &Data| -> Value {
        Value::Object(
            map.iter()
                .filter(|(key, _)| !skipped.contains(&key.as_str()))
                .map(|(key, value)| (key.clone(), value.clone()))
                .collect(),
        )
    };
    let expected = strip(&recorded);
    let actual = strip(&shown);
    let mut left_out = Vec::new();
    assert_eq!(first_diff("$", &expected, &actual, &mut left_out), None);
    // The key sets match (the order differs: GraphQL answers in selection order).
    assert_eq!(
        expected
            .as_object()
            .map(|m| m.keys().collect::<BTreeSet<_>>()),
        actual
            .as_object()
            .map(|m| m.keys().collect::<BTreeSet<_>>())
    );
    assert_eq!(left_out, NOT_RECORDED);
}

/// F2: the `typical` answer, minus what has no stored form, survives
/// `present(canonicalize(.))` unchanged.
#[test]
fn f2_typical_answer_survives_canonicalize_then_present() {
    let object = eck_probe();
    let mut recorded = created_record(TYPICAL_042);
    for dropped in ["searchVector", "fRelation", "fMorphRelationCompany"] {
        assert!(recorded.remove(dropped).is_some(), "{} recorded", dropped);
    }
    if let Some(Value::Array(files)) = recorded.get_mut("fFiles") {
        for file in files {
            let removed = file.as_object_mut().and_then(|f| f.remove("url"));
            assert!(removed.is_some(), "the file item has a url");
        }
    }

    let stored = canonicalize(&object, &recorded).expect("the recorded answer is acceptable");
    // Idempotent on the real record as well.
    assert_eq!(canonicalize(&object, &stored).as_ref(), Ok(&stored));
    let shown = present(&object, &stored);

    let expected = Value::Object(recorded);
    let actual = Value::Object(shown);
    let mut left_out = Vec::new();
    assert_eq!(first_diff("$", &expected, &actual, &mut left_out), None);
    assert_eq!(
        expected
            .as_object()
            .map(|m| m.keys().collect::<BTreeSet<_>>()),
        actual
            .as_object()
            .map(|m| m.keys().collect::<BTreeSet<_>>())
    );
    assert_eq!(left_out, NOT_RECORDED);
}
