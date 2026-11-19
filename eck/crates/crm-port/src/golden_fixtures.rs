//! Test support: builds the port's metadata view from the `fixtures` of the
//! golden files built on metadata (`resolve-order-by-leaves`,
//! `compute-cursor-arg-filter`, `order-by-columns-to-select`): upstream's FLAT
//! metadata (`flatObjectMetadatas`, `flatFieldMetadatas`,
//! `rootObjectMetadataId`; see the README of `eck/contract/js-golden/`).
//! Compiled for tests only.

use crate::port_metadata::{
    PortFieldMetadata, PortFieldSettings, PortObjectMetadata, RelationType,
};
use crm_core::metadata::FieldType;
use serde_json::Value;
use std::collections::HashMap;

/// A fixture: every field and object by id, and the root object's id.
pub struct Fixture {
    pub fields: HashMap<String, PortFieldMetadata>,
    pub objects: HashMap<String, PortObjectMetadata>,
    pub root: String,
}

impl Fixture {
    /// The fixture a row names (`row.fixture`) in the file's `fixtures` map.
    pub fn of(fixtures: &Option<Value>, name: Option<&str>) -> Fixture {
        let name = name.expect("the row names a fixture");
        let flat = fixtures
            .as_ref()
            .and_then(|all| all.get(name))
            .expect("the file has that fixture");
        Fixture::from_flat(flat)
    }

    /// From upstream's flat form.
    pub fn from_flat(flat: &Value) -> Fixture {
        let text = |value: &Value, key: &str| -> String {
            value[key].as_str().unwrap_or_default().to_string()
        };
        let mut fields = HashMap::new();
        for field in flat["flatFieldMetadatas"].as_array().into_iter().flatten() {
            let relation_type = match field["settings"]
                .get("relationType")
                .and_then(|value| value.as_str())
            {
                Some("MANY_TO_ONE") => Some(RelationType::ManyToOne),
                Some("ONE_TO_MANY") => Some(RelationType::OneToMany),
                _ => None,
            };
            let port_field = PortFieldMetadata {
                id: text(field, "id"),
                universal_identifier: text(field, "universalIdentifier"),
                name: text(field, "name"),
                object_metadata_id: text(field, "objectMetadataId"),
                field_type: FieldType::from_upstream(field["type"].as_str().unwrap_or_default()),
                is_nullable: field["isNullable"].as_bool().unwrap_or(true),
                relation_target_object_metadata_id: field["relationTargetObjectMetadataId"]
                    .as_str()
                    .map(String::from),
                morph_id: field["morphId"].as_str().map(String::from),
                settings: PortFieldSettings { relation_type },
            };
            fields.insert(port_field.id.clone(), port_field);
        }
        let mut objects = HashMap::new();
        for object in flat["flatObjectMetadatas"].as_array().into_iter().flatten() {
            let port_object = PortObjectMetadata {
                id: text(object, "id"),
                name_singular: text(object, "nameSingular"),
                field_ids: object["fieldIds"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|id| id.as_str().map(String::from))
                    .collect(),
            };
            objects.insert(port_object.id.clone(), port_object);
        }
        Fixture {
            fields,
            objects,
            root: text(flat, "rootObjectMetadataId"),
        }
    }
}

/// The `{object, fields, indexes}` spec of the part-3 golden files (`tools/lib_part3.js` `flatMapsOf`): the object
/// with its field and index ids, the fields the maps can resolve (`notInMaps` ones are left out) by id, the
/// indexes by id. `duplicate_criteria` of the object is returned as `None` (null / undefined / absent) or the
/// column groups.
#[allow(dead_code)] // shared test support: each golden test reads the parts it needs
pub struct FlatSpec {
    pub object: PortObjectMetadata,
    pub index_metadata_ids: Vec<String>,
    pub duplicate_criteria: Option<Vec<Vec<String>>>,
    pub fields_by_id: HashMap<String, PortFieldMetadata>,
    pub indexes_by_id: HashMap<String, crate::port_metadata::PortIndexMetadata>,
}

impl FlatSpec {
    pub fn of(input: &Value) -> FlatSpec {
        use crate::port_metadata::{PortIndexFieldMetadata, PortIndexMetadata};
        let strings = |value: &Value| -> Vec<String> {
            value
                .as_array()
                .into_iter()
                .flatten()
                .map(|id| id.as_str().unwrap_or_default().to_string())
                .collect()
        };
        let mut fields_by_id = HashMap::new();
        for f in input["fields"].as_array().into_iter().flatten() {
            if f.get("notInMaps").and_then(Value::as_bool) == Some(true) {
                continue;
            }
            let id = f["id"].as_str().unwrap_or_default().to_string();
            let relation_type = f
                .get("settings")
                .and_then(|settings| settings.get("relationType"))
                .and_then(Value::as_str)
                .and_then(RelationType::from_code);
            fields_by_id.insert(
                id.clone(),
                PortFieldMetadata {
                    id: id.clone(),
                    universal_identifier: f
                        .get("universalIdentifier")
                        .and_then(Value::as_str)
                        .unwrap_or(&id)
                        .to_string(),
                    name: f["name"].as_str().unwrap_or_default().to_string(),
                    object_metadata_id: "o".to_string(),
                    field_type: FieldType::from_upstream(f["type"].as_str().unwrap_or_default()),
                    is_nullable: true,
                    relation_target_object_metadata_id: None,
                    morph_id: f.get("morphId").and_then(Value::as_str).map(String::from),
                    settings: PortFieldSettings { relation_type },
                },
            );
        }
        let mut indexes_by_id = HashMap::new();
        for ix in input["indexes"].as_array().into_iter().flatten() {
            let id = ix["id"].as_str().unwrap_or_default().to_string();
            indexes_by_id.insert(
                id.clone(),
                PortIndexMetadata {
                    id,
                    is_unique: ix["isUnique"].as_bool().unwrap_or(false),
                    index_where_clause: ix["indexWhereClause"].as_str().map(String::from),
                    flat_index_field_metadatas: ix["fields"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .map(|f| PortIndexFieldMetadata {
                            field_metadata_id: f["fieldMetadataId"]
                                .as_str()
                                .unwrap_or_default()
                                .to_string(),
                            sub_field_name: f["subFieldName"].as_str().map(String::from),
                            order: f["order"].as_f64().unwrap_or(f64::NAN),
                        })
                        .collect(),
                },
            );
        }
        let object = &input["object"];
        FlatSpec {
            object: PortObjectMetadata {
                id: "o".to_string(),
                name_singular: object["nameSingular"].as_str().unwrap_or("o").to_string(),
                field_ids: strings(&object["fieldIds"]),
            },
            index_metadata_ids: strings(&object["indexMetadataIds"]),
            duplicate_criteria: object["duplicateCriteria"]
                .as_array()
                .map(|groups| groups.iter().map(strings).collect()),
            fields_by_id,
            indexes_by_id,
        }
    }
}
