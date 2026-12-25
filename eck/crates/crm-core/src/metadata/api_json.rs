//! The model from what Twenty's metadata API answers (WP-041).
//!
//! The queries that produce the JSON are constants here, next to the code
//! that reads it, so that the two cannot drift apart: [`OBJECTS_QUERY`],
//! [`FIELDS_QUERY`] (both paged by cursor), [`APPLICATIONS_QUERY`] and
//! [`WORKSPACE_QUERY`].
//!
//! Fields are listed through the top-level `fields` query, not through an
//! object's own `fields` / `fieldsList`: on the reference (v2.59.3) the
//! object's list leaves out the "tail" fields of a morph relation, the ones
//! that carry the join column (`fMorphRelationCompany`), and the model needs
//! them.
//!
//! [`workspace_from_api_json`] takes one document that holds the answers:
//!
//! ```text
//! { "workspaceId": "<uuid>",            or  "data": { "currentWorkspace": { "id": ... } }
//!   "objects":      <nodes>,
//!   "fields":       <nodes>,
//!   "applications": <nodes> }           (optional)
//! ```
//!
//! where `<nodes>` is any of: an array of nodes; a connection
//! `{"edges": [{"node": ...}]}`; the `data` of a GraphQL answer
//! (`{"fields": {"edges": ...}}`); or a whole answer (`{"data": ...}`, or a
//! recorded one, `{"response": {"data": ...}}`). A tool that pages through
//! the API concatenates the pages' nodes into arrays.

use std::collections::HashMap;

use serde_json::Value;
use thiserror::Error;
use uuid::Uuid;

use crate::metadata::field_type::FieldType;
use crate::metadata::model::{
    FieldMetadata, ObjectMetadata, RelationInfo, RelationType, WorkspaceMetadata,
};
use crate::metadata::naming::STANDARD_APPLICATION_UNIVERSAL_IDENTIFIER;

/// The objects, one page; pass `after` from the previous page's `endCursor`.
pub const OBJECTS_QUERY: &str = "query($after: ConnectionCursor) { objects(paging: {first: 200, after: $after}, filter: {}) { pageInfo { hasNextPage endCursor } edges { node { id universalIdentifier nameSingular namePlural isActive isSystem isRemote applicationId } } } }";

/// Every field of every object, one page; pass `after` from the previous
/// page's `endCursor`. Each node says which object it belongs to
/// (`objectMetadataId`).
pub const FIELDS_QUERY: &str = "query($after: ConnectionCursor) { fields(paging: {first: 200, after: $after}, filter: {}) { pageInfo { hasNextPage endCursor } edges { node { id universalIdentifier name type isNullable isUnique isActive isSystem defaultValue options settings morphId objectMetadataId relation { type targetObjectMetadata { id } targetFieldMetadata { id } } morphRelations { type sourceFieldMetadata { id } targetObjectMetadata { id } targetFieldMetadata { id } } } } } }";

/// The applications, to tell the standard one from the rest.
pub const APPLICATIONS_QUERY: &str = "{ findManyApplications { id universalIdentifier name } }";

/// The workspace's id.
pub const WORKSPACE_QUERY: &str = "{ currentWorkspace { id } }";

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum MetadataJsonError {
    #[error("the metadata JSON has no {0}")]
    Missing(&'static str),
    #[error("{what} is not {expected}")]
    WrongShape {
        what: String,
        expected: &'static str,
    },
    #[error("{what} is not a UUID: {value}")]
    BadUuid { what: String, value: String },
    #[error("the field {field} belongs to an object ({object}) the listing does not hold")]
    OrphanField { field: String, object: String },
}

fn wrong(what: impl Into<String>, expected: &'static str) -> MetadataJsonError {
    MetadataJsonError::WrongShape {
        what: what.into(),
        expected,
    }
}

/// Unwraps `{"response": ...}` and `{"data": ...}` envelopes.
fn unwrap_envelopes(value: &Value) -> &Value {
    let mut current = value;
    for envelope in ["response", "data"] {
        if let Some(inner) = current.get(envelope) {
            current = inner;
        }
    }
    current
}

/// Looks for `key` (under any envelope) and returns the nodes it holds;
/// `None` when there is no such key.
fn find_nodes<'a>(
    value: &'a Value,
    key: &str,
) -> Result<Option<Vec<&'a Value>>, MetadataJsonError> {
    match value.get(key).or_else(|| unwrap_envelopes(value).get(key)) {
        None => Ok(None),
        Some(found) => nodes_of(found, key).map(Some),
    }
}

/// An array of nodes, a connection's edges, or either of them inside
/// envelopes and under `key` again (a whole recorded answer stored under the
/// document's key).
fn nodes_of<'a>(value: &'a Value, key: &str) -> Result<Vec<&'a Value>, MetadataJsonError> {
    let value = unwrap_envelopes(value);
    let value = value
        .get(key)
        .filter(|inner| !inner.is_null())
        .unwrap_or(value);
    let node_of = |item: &'a Value| item.get("node").unwrap_or(item);
    match value {
        Value::Array(items) => Ok(items.iter().map(node_of).collect()),
        Value::Object(map) => match map.get("edges") {
            Some(Value::Array(edges)) => Ok(edges.iter().map(node_of).collect()),
            _ => Err(wrong(key, "an array of nodes or a connection")),
        },
        _ => Err(wrong(key, "an array of nodes or a connection")),
    }
}

fn string_of<'a>(node: &'a Value, key: &str, what: &str) -> Result<&'a str, MetadataJsonError> {
    node.get(key)
        .and_then(Value::as_str)
        .ok_or_else(|| wrong(format!("{what}.{key}"), "a string"))
}

fn uuid_of(text: &str, what: &str) -> Result<Uuid, MetadataJsonError> {
    Uuid::parse_str(text).map_err(|_| MetadataJsonError::BadUuid {
        what: what.to_string(),
        value: text.to_string(),
    })
}

fn uuid_at(node: &Value, key: &str, what: &str) -> Result<Uuid, MetadataJsonError> {
    uuid_of(string_of(node, key, what)?, &format!("{what}.{key}"))
}

fn optional_uuid(node: Option<&Value>, what: &str) -> Result<Option<Uuid>, MetadataJsonError> {
    match node {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(text)) => uuid_of(text, what).map(Some),
        Some(_) => Err(wrong(what, "a string")),
    }
}

/// `Some(value)` unless the key is absent or null.
fn plain(node: &Value, key: &str) -> Option<Value> {
    match node.get(key) {
        None | Some(Value::Null) => None,
        Some(value) => Some(value.clone()),
    }
}

fn relation_type_of(text: &str) -> Option<RelationType> {
    match text {
        "MANY_TO_ONE" => Some(RelationType::ManyToOne),
        "ONE_TO_MANY" => Some(RelationType::OneToMany),
        _ => None,
    }
}

fn relation_info(
    node: &Value,
    field_type: &FieldType,
    field_id: Uuid,
    universal_identifier: &str,
    what: &str,
) -> Result<RelationInfo, MetadataJsonError> {
    let settings = node.get("settings");
    let join_column = settings
        .and_then(|settings| settings.get("joinColumnName"))
        .and_then(Value::as_str);

    // `settings.relationType`, else the relation's own type.
    let relation_type = settings
        .and_then(|settings| settings.get("relationType"))
        .and_then(Value::as_str)
        .or_else(|| {
            node.get("relation")
                .and_then(|relation| relation.get("type"))
                .and_then(Value::as_str)
        })
        .and_then(relation_type_of);

    // The target: a relation says it directly; a morph relation lists its
    // targets, and the entry whose source is this field is ours (or the only
    // entry there is).
    let relation = node.get("relation").filter(|value| !value.is_null());
    let morph_entry = node
        .get("morphRelations")
        .and_then(Value::as_array)
        .and_then(|entries| {
            entries
                .iter()
                .find(|entry| {
                    entry
                        .get("sourceFieldMetadata")
                        .and_then(|source| source.get("id"))
                        .and_then(Value::as_str)
                        == Some(field_id.to_string().as_str())
                })
                .or(if entries.len() == 1 {
                    entries.first()
                } else {
                    None
                })
        });
    let target = relation.or(morph_entry);
    let target_object_id = optional_uuid(
        target
            .and_then(|target| target.get("targetObjectMetadata"))
            .and_then(|object| object.get("id")),
        &format!("{what}.relation.targetObjectMetadata.id"),
    )?;
    let target_field_id = optional_uuid(
        target
            .and_then(|target| target.get("targetFieldMetadata"))
            .and_then(|field| field.get("id")),
        &format!("{what}.relation.targetFieldMetadata.id"),
    )?;

    // The morph id: the API's `morphId`. An answer recorded before that key
    // was asked for (the WP-008 fixtures) has none; then a morph field is
    // the head exactly when it has no join column (the head is the one morph
    // field without a column), and any other morph id will do for a tail.
    let morph_id = if *field_type == FieldType::MorphRelation {
        match node.get("morphId") {
            Some(Value::String(text)) => Some(text.clone()),
            Some(_) => None,
            None if join_column.is_none() => Some(universal_identifier.to_string()),
            None => Some(format!("morph-of-{universal_identifier}")),
        }
    } else {
        None
    };

    Ok(RelationInfo {
        relation_type,
        target_object_id,
        target_field_id,
        morph_id,
    })
}

fn field_from_node(
    node: &Value,
    index: usize,
) -> Result<(Option<Uuid>, FieldMetadata), MetadataJsonError> {
    let what = format!("fields[{index}]");
    let id = uuid_at(node, "id", &what)?;
    let name = string_of(node, "name", &what)?.to_string();
    let what = format!("field {name}");
    let object_id = optional_uuid(
        node.get("objectMetadataId"),
        &format!("{what}.objectMetadataId"),
    )?;
    let field_type = FieldType::from_upstream(string_of(node, "type", &what)?);
    // The metadata API of the reference does not always hand out a field's
    // universal identifier (a recorded answer lacks it): the id stands in.
    let universal_identifier = node
        .get("universalIdentifier")
        .and_then(Value::as_str)
        .map(str::to_string)
        .unwrap_or_else(|| id.to_string());
    let relation = if field_type.is_relation() {
        Some(relation_info(
            node,
            &field_type,
            id,
            &universal_identifier,
            &what,
        )?)
    } else {
        None
    };
    Ok((
        object_id,
        FieldMetadata {
            id,
            universal_identifier,
            name,
            field_type,
            is_nullable: node
                .get("isNullable")
                .and_then(Value::as_bool)
                .unwrap_or(true),
            is_active: node
                .get("isActive")
                .and_then(Value::as_bool)
                .unwrap_or(true),
            relation,
            default_value: plain(node, "defaultValue"),
            options: plain(node, "options"),
            settings: plain(node, "settings"),
        },
    ))
}

/// The fields of an answer to [`FIELDS_QUERY`] (or of any of the shapes the
/// module doc lists, holding `fields`), in the order the answer gives them.
/// A type the model does not know becomes [`FieldType::Unknown`].
pub fn fields_from_api_json(value: &Value) -> Result<Vec<FieldMetadata>, MetadataJsonError> {
    let nodes = find_nodes(value, "fields")?.ok_or(MetadataJsonError::Missing("fields"))?;
    nodes
        .iter()
        .enumerate()
        .map(|(index, node)| field_from_node(node, index).map(|(_, field)| field))
        .collect()
}

fn workspace_id_of(value: &Value) -> Result<Uuid, MetadataJsonError> {
    let text = [value, unwrap_envelopes(value)]
        .into_iter()
        .find_map(|current| {
            current
                .get("workspaceId")
                .and_then(Value::as_str)
                .or_else(|| {
                    current
                        .get("currentWorkspace")
                        .and_then(|workspace| workspace.get("id"))
                        .and_then(Value::as_str)
                })
        })
        .ok_or(MetadataJsonError::Missing("workspaceId"))?;
    uuid_of(text, "workspaceId")
}

/// The workspace's objects and fields from the document the module doc
/// describes. Objects keep the listing's order, and so do each one's fields.
/// A field whose object the listing does not hold is an error: the two
/// listings were taken at different times, or one is partial.
///
/// `is_standard_app` is true for an object of the application whose
/// universal identifier is `STANDARD_APPLICATION_UNIVERSAL_IDENTIFIER`;
/// without an applications listing no object is. `node_owned` is false for
/// every object: an importer copies all of them.
pub fn workspace_from_api_json(value: &Value) -> Result<WorkspaceMetadata, MetadataJsonError> {
    let workspace_id = workspace_id_of(value)?;
    let object_nodes =
        find_nodes(value, "objects")?.ok_or(MetadataJsonError::Missing("objects"))?;
    let field_nodes = find_nodes(value, "fields")?.ok_or(MetadataJsonError::Missing("fields"))?;

    let mut standard_applications: Vec<Uuid> = Vec::new();
    if let Some(applications) =
        find_nodes(value, "applications")?.or(find_nodes(value, "findManyApplications")?)
    {
        for application in applications {
            let universal = application
                .get("universalIdentifier")
                .and_then(Value::as_str)
                .and_then(|text| Uuid::parse_str(text).ok());
            if universal == Some(STANDARD_APPLICATION_UNIVERSAL_IDENTIFIER) {
                standard_applications.push(uuid_at(application, "id", "application")?);
            }
        }
    }

    let mut objects: Vec<ObjectMetadata> = Vec::with_capacity(object_nodes.len());
    for (index, node) in object_nodes.iter().enumerate() {
        let what = format!("objects[{index}]");
        let application_id =
            optional_uuid(node.get("applicationId"), &format!("{what}.applicationId"))?;
        objects.push(ObjectMetadata {
            id: uuid_at(node, "id", &what)?,
            name_singular: string_of(node, "nameSingular", &what)?.to_string(),
            name_plural: string_of(node, "namePlural", &what)?.to_string(),
            is_active: node
                .get("isActive")
                .and_then(Value::as_bool)
                .unwrap_or(true),
            is_system: node
                .get("isSystem")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            is_standard_app: application_id.is_some_and(|id| standard_applications.contains(&id)),
            node_owned: false,
            fields: Vec::new(),
        });
    }

    let mut system: HashMap<Uuid, bool> = HashMap::new();
    for (index, node) in field_nodes.iter().enumerate() {
        let (object_id, field) = field_from_node(node, index)?;
        if let Some(flag) = node.get("isSystem").and_then(Value::as_bool) {
            system.insert(field.id, flag);
        }
        let object_id = object_id
            .ok_or_else(|| wrong(format!("field {}.objectMetadataId", field.name), "a string"))?;
        match objects.iter_mut().find(|object| object.id == object_id) {
            Some(object) => object.fields.push(field),
            None => {
                return Err(MetadataJsonError::OrphanField {
                    field: field.name,
                    object: object_id.to_string(),
                })
            }
        }
    }

    Ok(WorkspaceMetadata::new(workspace_id, objects)
        .with_system_fields(|field| system.get(&field.id).copied()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const FIELDS_030: &str = include_str!(
        "../../../../contract/v2.59.3/field-types/030-metadata-fields-eckProbe-after.json"
    );

    fn fixture() -> Value {
        serde_json::from_str(FIELDS_030).expect("fixture is JSON")
    }

    #[test]
    fn the_recorded_eck_probe_fields_load() {
        let fields = fields_from_api_json(&fixture()).expect("loads");
        assert_eq!(fields.len(), 37);
        let by_name = |name: &str| {
            fields
                .iter()
                .find(|field| field.name == name)
                .unwrap_or_else(|| panic!("no field {name}"))
        };
        assert_eq!(by_name("fText").field_type, FieldType::Text);
        assert_eq!(by_name("fRichText").field_type, FieldType::RichText);
        assert_eq!(by_name("fActor").field_type, FieldType::Actor);
        assert!(!by_name("createdAt").is_nullable);
        assert_eq!(by_name("createdAt").default_value, Some(json!("now")));
        assert_eq!(by_name("fText").default_value, None);
        assert_eq!(by_name("fText").options, None);
        assert_eq!(by_name("fText").settings, None);
        assert_eq!(
            by_name("fFiles").settings,
            Some(json!({"maxNumberOfValues": 5}))
        );
        // The options of a select, as recorded.
        let options = by_name("fSelect").options.clone().expect("options");
        let values: Vec<&str> = options
            .as_array()
            .expect("a list")
            .iter()
            .map(|option| option["value"].as_str().expect("value"))
            .collect();
        assert_eq!(values, ["ONE", "TWO", "THREE"]);
        // A default that is an object of quoted parts.
        assert_eq!(
            by_name("fActor")
                .default_value
                .as_ref()
                .map(|v| v["name"].clone()),
            Some(json!("'System'"))
        );
    }

    #[test]
    fn the_recorded_relations_load() {
        let fields = fields_from_api_json(&fixture()).expect("loads");
        let relation = fields.iter().find(|f| f.name == "fRelation").unwrap();
        let info = relation.relation.as_ref().expect("a relation");
        assert_eq!(info.relation_type, Some(RelationType::ManyToOne));
        assert_eq!(info.morph_id, None);
        let attachments = fields.iter().find(|f| f.name == "attachments").unwrap();
        assert_eq!(
            attachments.relation.as_ref().unwrap().relation_type,
            Some(RelationType::OneToMany)
        );
        // The answer carries no morph id: the head is the morph field without
        // a join column, its tail the one with.
        let head = fields.iter().find(|f| f.name == "fMorphRelation").unwrap();
        let tail = fields
            .iter()
            .find(|f| f.name == "fMorphRelationCompany")
            .unwrap();
        assert!(head.is_morph_head());
        assert!(!tail.is_morph_head());
    }

    #[test]
    fn a_unknown_type_is_kept_not_refused() {
        let value = json!({"data": {"fields": {"edges": [{"node": {
            "id": "00000000-0000-4000-8000-000000000001",
            "objectMetadataId": "00000000-0000-4000-8000-000000000002",
            "name": "odd", "type": "HOLOGRAM", "isNullable": true
        }}]}}});
        let fields = fields_from_api_json(&value).unwrap();
        assert_eq!(fields[0].field_type, FieldType::Unknown("HOLOGRAM".into()));
        assert!(fields[0].relation.is_none());
        assert_eq!(
            fields[0].universal_identifier,
            "00000000-0000-4000-8000-000000000001"
        );
    }

    #[test]
    fn a_workspace_from_the_document() {
        let document = json!({
            "workspaceId": "20202020-1c25-4d02-bf25-6aeccf7ea419",
            "applications": [
                {"id": "00000000-0000-4000-8000-0000000000a1", "universalIdentifier": "20202020-64aa-4b6f-b003-9c74b97cee20", "name": "Standard"},
                {"id": "00000000-0000-4000-8000-0000000000a2", "universalIdentifier": "00000000-0000-4000-8000-0000000000a2", "name": "Custom"}
            ],
            "objects": [
                {"id": "00000000-0000-4000-8000-000000000001", "nameSingular": "company", "namePlural": "companies", "isActive": true, "isSystem": false, "applicationId": "00000000-0000-4000-8000-0000000000a1"},
                {"id": "00000000-0000-4000-8000-000000000002", "nameSingular": "eckProbe", "namePlural": "eckProbes", "isActive": true, "isSystem": false, "applicationId": "00000000-0000-4000-8000-0000000000a2"}
            ],
            "fields": [
                {"id": "00000000-0000-4000-8000-0000000000f1", "objectMetadataId": "00000000-0000-4000-8000-000000000002", "name": "id", "type": "UUID"},
                {"id": "00000000-0000-4000-8000-0000000000f2", "objectMetadataId": "00000000-0000-4000-8000-000000000001", "name": "id", "type": "UUID"},
                {"id": "00000000-0000-4000-8000-0000000000f3", "objectMetadataId": "00000000-0000-4000-8000-000000000002", "name": "name", "type": "TEXT"}
            ]
        });
        let workspace = workspace_from_api_json(&document).unwrap();
        assert_eq!(
            workspace.workspace_id(),
            Uuid::parse_str("20202020-1c25-4d02-bf25-6aeccf7ea419").unwrap()
        );
        let company = workspace.object_by_name_singular("company").unwrap();
        assert!(company.is_standard_app);
        assert_eq!(company.fields.len(), 1);
        let probe = workspace.object_by_name_plural("eckProbes").unwrap();
        assert!(!probe.is_standard_app);
        assert_eq!(probe.table_name(), "_eckProbe");
        let names: Vec<&str> = probe.fields.iter().map(|f| f.name.as_str()).collect();
        assert_eq!(names, ["id", "name"]);
        assert!(!probe.node_owned);
    }

    #[test]
    fn a_workspace_from_graphql_answers_and_an_orphan_is_refused() {
        let objects = json!({"data": {"objects": {"edges": [{"node": {
            "id": "00000000-0000-4000-8000-000000000001",
            "nameSingular": "note", "namePlural": "notes"
        }}]}}});
        let fields_ok = json!({"data": {"fields": {"edges": [{"node": {
            "id": "00000000-0000-4000-8000-0000000000f1",
            "objectMetadataId": "00000000-0000-4000-8000-000000000001",
            "name": "id", "type": "UUID"
        }}]}}});
        let document = json!({
            "data": {"currentWorkspace": {"id": "20202020-1c25-4d02-bf25-6aeccf7ea419"}},
            "objects": objects, "fields": fields_ok,
        });
        let workspace = workspace_from_api_json(&document).unwrap();
        assert_eq!(workspace.objects().len(), 1);

        let fields_orphan = json!({"fields": [{
            "id": "00000000-0000-4000-8000-0000000000f1",
            "objectMetadataId": "00000000-0000-4000-8000-0000000000ff",
            "name": "id", "type": "UUID"
        }]});
        let document = json!({
            "workspaceId": "20202020-1c25-4d02-bf25-6aeccf7ea419",
            "objects": objects, "fields": fields_orphan,
        });
        assert!(matches!(
            workspace_from_api_json(&document),
            Err(MetadataJsonError::OrphanField { .. })
        ));
        assert!(matches!(
            workspace_from_api_json(&json!({"objects": [], "fields": []})),
            Err(MetadataJsonError::Missing("workspaceId"))
        ));
    }

    #[test]
    fn a_morph_relation_takes_its_target_from_the_morph_relations() {
        let value = json!({"fields": [{
            "id": "00000000-0000-4000-8000-0000000000f1",
            "universalIdentifier": "head-uid",
            "objectMetadataId": "00000000-0000-4000-8000-000000000001",
            "name": "owner", "type": "MORPH_RELATION", "morphId": "head-uid",
            "settings": {"relationType": "MANY_TO_ONE"},
            "relation": null,
            "morphRelations": [{
                "type": "MANY_TO_ONE",
                "sourceFieldMetadata": {"id": "00000000-0000-4000-8000-0000000000f1"},
                "targetObjectMetadata": {"id": "00000000-0000-4000-8000-0000000000c1"},
                "targetFieldMetadata": {"id": "00000000-0000-4000-8000-0000000000c2"}
            }]
        }]});
        let fields = fields_from_api_json(&value).unwrap();
        let info = fields[0].relation.as_ref().unwrap();
        assert!(fields[0].is_morph_head());
        assert_eq!(
            info.target_object_id,
            Some(Uuid::parse_str("00000000-0000-4000-8000-0000000000c1").unwrap())
        );
        assert_eq!(
            info.target_field_id,
            Some(Uuid::parse_str("00000000-0000-4000-8000-0000000000c2").unwrap())
        );
    }

    #[test]
    fn the_queries_ask_for_what_the_loader_reads() {
        for key in [
            "id",
            "universalIdentifier",
            "name",
            "type",
            "isNullable",
            "isActive",
            "isSystem",
            "defaultValue",
            "options",
            "settings",
            "morphId",
            "objectMetadataId",
            "relation",
            "morphRelations",
        ] {
            assert!(FIELDS_QUERY.contains(key), "FIELDS_QUERY lacks {key}");
        }
        for key in [
            "id",
            "nameSingular",
            "namePlural",
            "isActive",
            "isSystem",
            "applicationId",
        ] {
            assert!(OBJECTS_QUERY.contains(key), "OBJECTS_QUERY lacks {key}");
        }
        assert!(APPLICATIONS_QUERY.contains("universalIdentifier"));
    }
}
