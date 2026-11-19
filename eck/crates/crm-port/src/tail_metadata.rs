//! The narrow metadata view of the TAIL of the porting queue (Q-043 to Q-053). It is separate from
//! `port_metadata.rs` (first part of the queue, being repaired by another worker) on purpose: the tail modules must
//! not depend on a file whose structs may change, and golden fixtures here are upstream's FLAT metadata
//! (`flatObjectMetadatas`, `flatFieldMetadatas` as produced by `tail-tools/gen_*.js`) loaded as they are.
//!
//! Every attribute upstream's flat entities carry is available twice: typed accessors for what the tail items have
//! needed so far, and the entity's raw JSON (`TailField::raw`, `TailObject::raw`) for anything else. A module that
//! needs a further typed attribute adds an accessor in ITS OWN file (an `impl TailField` block may live in any module
//! of the crate) rather than editing this one.

use crm_core::metadata::FieldType;
use serde_json::Value;
use std::collections::HashMap;

/// `FlatFieldMetadata` / `OrmFlatFieldMetadata`, narrowed.
#[derive(Debug, Clone, PartialEq)]
pub struct TailField {
    pub id: String,
    pub universal_identifier: String,
    pub name: String,
    pub object_metadata_id: String,
    /// The upstream `FieldMetadataType` string, as crm-core's enum (unknown strings land in its `Other`).
    pub field_type: FieldType,
    pub is_nullable: bool,
    pub relation_target_object_metadata_id: Option<String>,
    pub morph_id: Option<String>,
    /// `settings.relationType` (`MANY_TO_ONE` / `ONE_TO_MANY`) when set.
    pub relation_type: Option<String>,
    /// The flat entity exactly as given (all other attributes: `settings`, `options`, `defaultValue`, `label`, ...).
    pub raw: Value,
}

impl TailField {
    /// `isMorphRelationHead`-style check of `port_metadata`: a MORPH_RELATION whose universal identifier is its own
    /// `morphId` (upstream's `isMorphOrRelationFlatFieldMetadata` excludes such heads).
    pub fn is_morph_relation_head(&self) -> bool {
        self.field_type == FieldType::MorphRelation
            && self.morph_id.as_deref() == Some(self.universal_identifier.as_str())
    }

    /// `isMorphOrRelationFlatFieldMetadata`.
    pub fn is_morph_or_relation(&self) -> bool {
        matches!(
            self.field_type,
            FieldType::Relation | FieldType::MorphRelation
        ) && !self.is_morph_relation_head()
    }

    pub fn is_composite(&self) -> bool {
        self.field_type.is_composite()
    }

    /// A raw attribute of the flat entity (`None` when absent or `undefined`).
    pub fn attribute(&self, key: &str) -> Option<&Value> {
        self.raw.get(key)
    }
}

/// `FlatObjectMetadata`, narrowed.
#[derive(Debug, Clone, PartialEq)]
pub struct TailObject {
    pub id: String,
    pub name_singular: String,
    pub name_plural: Option<String>,
    pub field_ids: Vec<String>,
    pub raw: Value,
}

/// The two flat entity maps of a workspace and the `objectIdByNameSingular` index
/// (upstream builds it from the object maps).
#[derive(Debug, Clone, Default)]
pub struct TailMetadata {
    pub objects: HashMap<String, TailObject>,
    pub fields: HashMap<String, TailField>,
    pub object_id_by_name_singular: HashMap<String, String>,
}

fn text(value: &Value, key: &str) -> Option<String> {
    value
        .get(key)
        .and_then(|v| v.as_str())
        .map(|s| s.to_string())
}

impl TailMetadata {
    /// Build from upstream's flat form: `flat_objects` and `flat_fields` are the JSON arrays
    /// (`flatObjectMetadatas`, `flatFieldMetadatas`) of a golden fixture.
    pub fn from_flat(flat_objects: &[Value], flat_fields: &[Value]) -> TailMetadata {
        let mut metadata = TailMetadata::default();
        for object in flat_objects {
            let Some(id) = text(object, "id") else {
                continue;
            };
            let parsed = TailObject {
                id: id.clone(),
                name_singular: text(object, "nameSingular").unwrap_or_default(),
                name_plural: text(object, "namePlural"),
                field_ids: object
                    .get("fieldIds")
                    .and_then(|v| v.as_array())
                    .map(|a| {
                        a.iter()
                            .filter_map(|x| x.as_str().map(String::from))
                            .collect()
                    })
                    .unwrap_or_default(),
                raw: object.clone(),
            };
            metadata
                .object_id_by_name_singular
                .insert(parsed.name_singular.clone(), id.clone());
            metadata.objects.insert(id, parsed);
        }
        for field in flat_fields {
            let Some(id) = text(field, "id") else {
                continue;
            };
            let parsed = TailField {
                universal_identifier: text(field, "universalIdentifier")
                    .unwrap_or_else(|| id.clone()),
                id: id.clone(),
                name: text(field, "name").unwrap_or_default(),
                object_metadata_id: text(field, "objectMetadataId").unwrap_or_default(),
                field_type: FieldType::from_upstream(&text(field, "type").unwrap_or_default()),
                is_nullable: field
                    .get("isNullable")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(true),
                relation_target_object_metadata_id: text(field, "relationTargetObjectMetadataId"),
                morph_id: text(field, "morphId"),
                relation_type: field
                    .get("settings")
                    .and_then(|s| s.get("relationType"))
                    .and_then(|v| v.as_str())
                    .map(String::from),
                raw: field.clone(),
            };
            metadata.fields.insert(id, parsed);
        }
        metadata
    }

    /// The fields of an object in `fieldIds` order (ids missing from the map are skipped; upstream would throw
    /// `findFlatEntityByIdInFlatEntityMapsOrThrow`, callers that need the throw use [`Self::field_or_none`]).
    pub fn fields_of<'a>(
        &'a self,
        object: &'a TailObject,
    ) -> impl Iterator<Item = &'a TailField> + 'a {
        object.field_ids.iter().filter_map(|id| self.fields.get(id))
    }

    pub fn field_or_none(&self, id: &str) -> Option<&TailField> {
        self.fields.get(id)
    }

    pub fn object_or_none(&self, id: &str) -> Option<&TailObject> {
        self.objects.get(id)
    }

    pub fn object_by_name_singular(&self, name_singular: &str) -> Option<&TailObject> {
        self.object_id_by_name_singular
            .get(name_singular)
            .and_then(|id| self.objects.get(id))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn loads_flat_entities_and_heads() {
        let objects = vec![json!({"id":"o","nameSingular":"person","fieldIds":["f1","f2"]})];
        let fields = vec![
            json!({"id":"f1","name":"name","type":"FULL_NAME","objectMetadataId":"o"}),
            json!({"id":"f2","universalIdentifier":"m","morphId":"m","name":"owner","type":"MORPH_RELATION","objectMetadataId":"o","settings":{"relationType":"MANY_TO_ONE"}}),
        ];
        let metadata = TailMetadata::from_flat(&objects, &fields);
        let object = metadata.object_by_name_singular("person").unwrap();
        let loaded: Vec<_> = metadata
            .fields_of(object)
            .map(|f| f.name.as_str())
            .collect();
        assert_eq!(loaded, ["name", "owner"]);
        assert!(metadata.fields["f1"].is_composite());
        assert!(metadata.fields["f2"].is_morph_relation_head());
        assert!(!metadata.fields["f2"].is_morph_or_relation());
        assert_eq!(
            metadata.fields["f2"].relation_type.as_deref(),
            Some("MANY_TO_ONE")
        );
    }
}
