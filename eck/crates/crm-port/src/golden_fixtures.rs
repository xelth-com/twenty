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
