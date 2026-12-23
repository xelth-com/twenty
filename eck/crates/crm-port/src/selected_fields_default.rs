//! Q-037 `selected_fields_default`: what the REST API selects when no `fields` parameter is given.
//!
//! Ports:
//! - `packages/twenty-server/src/engine/api/common/common-select-fields/utils/build-field-selection.util.ts` ->
//!   [`build_field_selection`]
//! - `.../utils/compute-default-field-names-to-select.util.ts` -> [`compute_default_field_names_to_select`]
//! - `.../utils/build-relation-selection-from-depth.util.ts` -> [`build_relation_selection_from_depth`]
//! - `.../utils/get-is-flat-field-a-join-column.util.ts` -> [`get_is_flat_field_a_join_column`]
//! - `.../utils/get-is-flat-field-a-junction-relation-field.ts` -> [`get_is_flat_field_a_junction_relation_field`]
//! - `.../utils/is-relation-target-excluded-from-selection.util.ts` ->
//!   [`is_relation_target_excluded_from_selection`] (`STANDARD_OBJECTS.timelineActivity.universalIdentifier`)
//! - `.../types/selection-depth.type.ts` (`0 | 1 | 2`; a depth is an `Option<f64>` here: `undefined` and `null`
//!   are `None`), `common-select-fields/constants/max-selection-depth.constant.ts` (Q-002's `MAX_SELECTION_DEPTH`)
//! - `.../common-query-runners/utils/compute-max-field-count-per-record.util.ts` ->
//!   [`compute_max_field_count_per_record`]
//! - `.../rest/input-request-parsers/constants/rest-api-default-max-fields.constant.ts` ->
//!   [`REST_API_DEFAULT_MAX_FIELDS`]
//! - twenty-shared `metadata/check-if-field-is-label-identifier.util.ts` / `check-if-field-is-image-identifier.util.ts`
//!   -> [`check_if_field_is_label_identifier`] / [`check_if_field_is_image_identifier`]
//! - flat-entity `find-many-flat-entity-by-id-in-flat-entity-maps-or-throw.util.ts` (with
//!   `get-sub-flat-entity-by-ids-maps-or-throw.util.ts` and
//!   `add-flat-entity-to-flat-entity-maps-through-mutation-or-throw.util.ts`) -> [`find_many_flat_entity_by_id_or_throw`]
//!
//! JS behaviour that leaks in (pinned by `selected-fields-default.json`): the selection objects are plain objects, so
//! integer-like field names come first in ascending order and a repeated name overwrites in place;
//! `Object.values(byUniversalIdentifier)` lists integer-like universal identifiers first; a repeated field id in
//! `fieldIds` throws ENTITY_ALREADY_EXISTS and a missing one ENTITY_NOT_FOUND; a RELATION / MORPH_RELATION field
//! with null or missing `settings` throws `Cannot read properties of null (reading 'relationType')`;
//! `checkIfFieldIsImageIdentifier` compares with `===`, so an `undefined` field id equals an `undefined` identifier;
//! `Array.prototype.sort()` of field names is by UTF-16 code units; `slice(0, max)` truncates fractions and treats a
//! negative or NaN `max` like the spec of `slice`.
//!
//! Not covered: a field named `__proto__`, non-string identifiers.

use crate::composite_type_definitions::composite_type_definition;
use crate::filter_arg_processor::{build_field_maps, lookup, MapEntry};
use crate::graphql_ast_helpers::GqlError;
use crate::group_by_args::settings_relation_type;
use crate::js::{js_order_own_keys, js_slice_range};
use crate::query_constants::MAX_SELECTION_DEPTH;
use crate::tail_metadata::{TailField, TailObject};
use crm_core::metadata::FieldType;
use serde_json::{Map, Value};
use std::collections::{HashMap, HashSet};

/// `REST_API_DEFAULT_MAX_FIELDS`.
pub const REST_API_DEFAULT_MAX_FIELDS: usize = 200;

/// `STANDARD_OBJECTS.timelineActivity.universalIdentifier` (twenty-shared `standard-object-universal-identifiers.constant.ts`).
pub const TIMELINE_ACTIVITY_UNIVERSAL_IDENTIFIER: &str = "20202020-6736-4337-b5c4-8b39fae325a5";

/// `TWENTY_STANDARD_APPLICATION_UNIVERSAL_IDENTIFIER` (twenty-shared `application/constants`).
pub const TWENTY_STANDARD_APPLICATION_UNIVERSAL_IDENTIFIER: &str =
    "20202020-64aa-4b6f-b003-9c74b97cee20";

const ENTITY_NOT_FOUND: &str = "Could not find flat entity in maps";

fn entity_not_found() -> GqlError {
    GqlError::FlatEntityMaps {
        message: ENTITY_NOT_FOUND.to_string(),
        code: "ENTITY_NOT_FOUND".to_string(),
    }
}

/// `obj[key] = value` on a plain JS object held as an ordered list: a repeated key keeps its first position.
fn assign(entries: &mut Vec<(String, Value)>, key: String, value: Value) {
    match entries.iter_mut().find(|(existing, _)| *existing == key) {
        Some(slot) => slot.1 = value,
        None => entries.push((key, value)),
    }
}

/// `findManyFlatEntityByIdInFlatEntityMapsOrThrow`: every id must be found (ENTITY_NOT_FOUND) and no universal
/// identifier may repeat (ENTITY_ALREADY_EXISTS); the result is `Object.values` of the sub-map keyed by universal
/// identifier, so integer-like universal identifiers come first.
pub fn find_many_flat_entity_by_id_or_throw<'a>(
    ids: &[String],
    fields: &'a HashMap<String, TailField>,
) -> Result<Vec<&'a TailField>, GqlError> {
    let mut found: Vec<(&str, &'a TailField)> = Vec::new();
    for id in ids {
        let field = fields.get(id).ok_or_else(entity_not_found)?;
        if found
            .iter()
            .any(|(uid, _)| *uid == field.universal_identifier)
        {
            return Err(GqlError::FlatEntityMaps {
                message: format!(
                    "addFlatEntityToFlatEntityMapsThroughMutationOrThrow: flat entity to add already exists (universalIdentifier: {})",
                    field.universal_identifier
                ),
                code: "ENTITY_ALREADY_EXISTS".to_string(),
            });
        }
        found.push((field.universal_identifier.as_str(), field));
    }
    found.sort_by_key(|(uid, _)| {
        crate::js_inspect::array_index(uid).map_or((1u8, 0u32), |n| (0, n))
    });
    Ok(found.into_iter().map(|(_, field)| field).collect())
}

/// `field.id === value` with `undefined` ids and identifiers: `None` is `undefined`, `Some(Null)` is `null`.
fn id_strict_equals(field_id: Option<&str>, value: Option<&Value>) -> bool {
    match (field_id, value) {
        (None, None) => true,
        (Some(id), Some(Value::String(text))) => id == text,
        _ => false,
    }
}

/// `checkIfFieldIsLabelIdentifier`: the field with the object's `labelIdentifierFieldMetadataId`, or the field named
/// `name` when the object has none.
pub fn check_if_field_is_label_identifier(
    field_id: Option<&str>,
    field_name: &str,
    label_identifier_field_metadata_id: Option<&Value>,
) -> bool {
    match label_identifier_field_metadata_id.filter(|value| !value.is_null()) {
        Some(label_id) => id_strict_equals(field_id, Some(label_id)),
        None => field_name == "name",
    }
}

/// `checkIfFieldIsImageIdentifier`: `domainName` of a `company`, or the field with the object's
/// `imageIdentifierFieldMetadataId`.
pub fn check_if_field_is_image_identifier(
    field_id: Option<&str>,
    field_name: &str,
    name_singular: &str,
    image_identifier_field_metadata_id: Option<&Value>,
) -> bool {
    if name_singular == "company" && field_name == "domainName" {
        return true;
    }
    id_strict_equals(field_id, image_identifier_field_metadata_id)
}

/// `buildFieldSelection`: the selectable fields of an object as `{ name: true | { sub: true } }`; MANY_TO_ONE
/// relations as their join column, morph heads and unreadable fields left out; with
/// `only_use_label_identifier_fields_in_relations` only `id` and the label / image identifier fields.
pub fn build_field_selection(
    unreadable_field_metadata_ids: &HashSet<String>,
    flat_object_metadata: &TailObject,
    flat_fields: &[&TailField],
    only_use_label_identifier_fields_in_relations: bool,
) -> Result<Map<String, Value>, GqlError> {
    let mut result: Vec<(String, Value)> = Vec::new();

    for flat_field in flat_fields {
        if unreadable_field_metadata_ids.contains(&flat_field.id)
            || flat_field.is_morph_relation_head()
        {
            continue;
        }

        if only_use_label_identifier_fields_in_relations {
            let field_is_label_identifier = check_if_field_is_label_identifier(
                Some(&flat_field.id),
                &flat_field.name,
                flat_object_metadata
                    .raw
                    .get("labelIdentifierFieldMetadataId"),
            );
            let field_is_image_identifier = check_if_field_is_image_identifier(
                Some(&flat_field.id),
                &flat_field.name,
                &flat_object_metadata.name_singular,
                flat_object_metadata
                    .raw
                    .get("imageIdentifierFieldMetadataId"),
            );
            let field_is_id_field = flat_field.name == "id";
            if !field_is_label_identifier && !field_is_image_identifier && !field_is_id_field {
                continue;
            }
        }

        if flat_field.field_type.is_composite() {
            let Some(composite_type) = composite_type_definition(&flat_field.field_type) else {
                return Err(GqlError::Plain(format!(
                    "Composite type definition not found for type: {}",
                    flat_field.field_type.as_upstream()
                )));
            };
            let mut composite_fields = Map::new();
            for property in composite_type.properties {
                composite_fields.insert(property.name.to_string(), Value::Bool(true));
            }
            assign(
                &mut result,
                flat_field.name.clone(),
                Value::Object(composite_fields),
            );
        } else if matches!(
            flat_field.field_type,
            FieldType::Relation | FieldType::MorphRelation
        ) && settings_relation_type(flat_field)?.as_deref() == Some("MANY_TO_ONE")
        {
            assign(
                &mut result,
                format!("{}Id", flat_field.name),
                Value::Bool(true),
            );
        } else {
            assign(&mut result, flat_field.name.clone(), Value::Bool(true));
        }
    }

    Ok(js_order_own_keys(result))
}

/// The members of the object that [`compute_default_field_names_to_select`] reads.
#[derive(Debug, Clone, Default)]
pub struct DefaultFieldsObject {
    pub label_identifier_field_metadata_id: Option<String>,
    pub image_identifier_field_metadata_id: Option<String>,
    pub application_id: Option<String>,
    pub application_universal_identifier: Option<String>,
}

/// The members of a readable field that [`compute_default_field_names_to_select`] reads.
#[derive(Debug, Clone)]
pub struct ReadableField {
    pub id: String,
    pub application_id: Option<String>,
    pub name: String,
}

/// `computeDefaultFieldNamesToSelect`: every readable field name (in field order) when the object has at most
/// `maximum_default_field_count` fields (or no maximum, `None`); otherwise the first `maximum` names of: `id`, the
/// label identifier, the image identifier, `createdAt`, `updatedAt`, `deletedAt`, `position`, the standard-app
/// fields alphabetically, then all fields alphabetically. The result is the ordered `Set`.
pub fn compute_default_field_names_to_select(
    flat_object_metadata: &DefaultFieldsObject,
    readable_flat_fields: &[ReadableField],
    maximum_default_field_count: Option<f64>,
) -> Vec<String> {
    let mut field_names: Vec<String> = Vec::new();
    for field in readable_flat_fields {
        if !field_names.contains(&field.name) {
            field_names.push(field.name.clone());
        }
    }

    let Some(maximum) = maximum_default_field_count else {
        return field_names;
    };
    if (readable_flat_fields.len() as f64) <= maximum {
        return field_names;
    }

    let name_of_id = |id: &Option<String>| -> Option<String> {
        readable_flat_fields
            .iter()
            .find(|flat_field| Some(&flat_field.id) == id.as_ref())
            .map(|flat_field| flat_field.name.clone())
    };
    let mut priority_field_names: Vec<String> = vec!["id".to_string()];
    priority_field_names.extend(name_of_id(
        &flat_object_metadata.label_identifier_field_metadata_id,
    ));
    priority_field_names.extend(name_of_id(
        &flat_object_metadata.image_identifier_field_metadata_id,
    ));
    priority_field_names.extend(
        ["createdAt", "updatedAt", "deletedAt", "position"]
            .iter()
            .map(|name| name.to_string()),
    );

    let is_standard_object = flat_object_metadata
        .application_universal_identifier
        .as_deref()
        == Some(TWENTY_STANDARD_APPLICATION_UNIVERSAL_IDENTIFIER);

    // `[...fieldNames].sort()`: by UTF-16 code units
    let mut alphabetic_field_names = field_names.clone();
    alphabetic_field_names.sort_by(|a, b| a.encode_utf16().cmp(b.encode_utf16()));
    let standard_field_names: HashSet<&str> = readable_flat_fields
        .iter()
        .filter(|field| {
            is_standard_object && field.application_id == flat_object_metadata.application_id
        })
        .map(|field| field.name.as_str())
        .collect();

    let mut ordered_field_names: Vec<String> = Vec::new();
    let candidates = priority_field_names
        .iter()
        .chain(
            alphabetic_field_names
                .iter()
                .filter(|name| standard_field_names.contains(name.as_str())),
        )
        .chain(alphabetic_field_names.iter());
    for name in candidates {
        if !ordered_field_names.contains(name) && field_names.contains(name) {
            ordered_field_names.push(name.clone());
        }
    }

    let range = js_slice_range(ordered_field_names.len(), 0.0, Some(maximum));
    ordered_field_names[range].to_vec()
}

/// `getIsFlatFieldAJoinColumn`: the field's `settings` has a `junctionTargetFieldId` key (`in`: present even when its
/// value is undefined), or it is one of the hard-coded activity targets `noteTargets` / `taskTargets`.
pub fn get_is_flat_field_a_join_column(flat_field: &TailField) -> bool {
    let is_join_column = match flat_field.attribute("settings") {
        Some(Value::Object(settings)) => settings.contains_key("junctionTargetFieldId"),
        _ => false,
    };
    is_join_column || flat_field.name == "noteTargets" || flat_field.name == "taskTargets"
}

/// `getIsFlatFieldAJunctionRelationField`: `settings.relationType` is MANY_TO_ONE, or the field is the hard-coded
/// `note` / `task`.
pub fn get_is_flat_field_a_junction_relation_field(flat_field: &TailField) -> bool {
    let is_junction_relation_field = match flat_field.attribute("settings") {
        Some(Value::Object(settings)) => {
            settings.get("relationType").and_then(Value::as_str) == Some("MANY_TO_ONE")
        }
        _ => false,
    };
    is_junction_relation_field || flat_field.name == "note" || flat_field.name == "task"
}

/// `isRelationTargetExcludedFromSelection`: the timeline activity object.
pub fn is_relation_target_excluded_from_selection(universal_identifier: Option<&str>) -> bool {
    universal_identifier == Some(TIMELINE_ACTIVITY_UNIVERSAL_IDENTIFIER)
}

/// The arguments of [`build_relation_selection_from_depth`] that stay the same through the recursion.
pub struct RelationSelectionContext<'a> {
    pub flat_object_metadata_maps: &'a HashMap<String, TailObject>,
    pub flat_field_metadata_maps: &'a HashMap<String, TailField>,
    pub unreadable_field_metadata_ids: &'a HashSet<String>,
    pub readable_object_metadata_ids: &'a HashSet<String>,
    pub only_use_label_identifier_fields_in_relations: bool,
    pub recurse_into_junction_table_relations: bool,
}

/// `buildRelationSelectionFromDepth`: depth 0 (or none) selects no relation, depth 2 expands each relation once
/// and recurses one level (depth 1) into it, junction tables recurse when `recurse_into_junction_table_relations`.
pub fn build_relation_selection_from_depth(
    context: &RelationSelectionContext<'_>,
    flat_fields: &[&TailField],
    depth: Option<f64>,
    current_depth_level_is_a_junction_table: bool,
) -> Result<Map<String, Value>, GqlError> {
    let Some(depth) = depth.filter(|depth| *depth != 0.0) else {
        return Ok(Map::new());
    };

    let mut relations_select_fields: Vec<(String, Value)> = Vec::new();

    for flat_field in flat_fields {
        if !matches!(
            flat_field.field_type,
            FieldType::Relation | FieldType::MorphRelation
        ) {
            continue;
        }
        if context
            .unreadable_field_metadata_ids
            .contains(&flat_field.id)
        {
            continue;
        }
        if current_depth_level_is_a_junction_table
            && !get_is_flat_field_a_junction_relation_field(flat_field)
        {
            continue;
        }
        if flat_field.is_morph_relation_head() {
            continue;
        }

        let relation_target_object_metadata = flat_field
            .relation_target_object_metadata_id
            .as_deref()
            .and_then(|id| context.flat_object_metadata_maps.get(id))
            .ok_or_else(entity_not_found)?;

        if !context
            .readable_object_metadata_ids
            .contains(&relation_target_object_metadata.id)
        {
            continue;
        }
        if is_relation_target_excluded_from_selection(
            relation_target_object_metadata
                .raw
                .get("universalIdentifier")
                .and_then(Value::as_str),
        ) {
            continue;
        }

        let relation_flat_fields = find_many_flat_entity_by_id_or_throw(
            &relation_target_object_metadata.field_ids,
            context.flat_field_metadata_maps,
        )?;

        let relation_field_select_fields = build_field_selection(
            context.unreadable_field_metadata_ids,
            relation_target_object_metadata,
            &relation_flat_fields,
            context.only_use_label_identifier_fields_in_relations,
        )?;

        if relation_field_select_fields.is_empty() {
            continue;
        }

        let flat_field_is_join_column = get_is_flat_field_a_join_column(flat_field);

        let is_first_depth_level = depth == f64::from(MAX_SELECTION_DEPTH)
            && flat_field.relation_target_object_metadata_id.is_some();
        let should_recurse_into_relation = is_first_depth_level
            || (flat_field_is_join_column && context.recurse_into_junction_table_relations);
        let next_level_is_a_junction_table = flat_field_is_join_column;

        if should_recurse_into_relation {
            let nested_relation_field_select_fields = build_relation_selection_from_depth(
                context,
                &relation_flat_fields,
                Some(1.0),
                next_level_is_a_junction_table,
            )?;
            // `{ ...relationFieldSelectFields, ...nestedRelationFieldSelectFields }`
            let mut merged: Vec<(String, Value)> =
                relation_field_select_fields.into_iter().collect();
            for (key, value) in nested_relation_field_select_fields {
                assign(&mut merged, key, value);
            }
            assign(
                &mut relations_select_fields,
                flat_field.name.clone(),
                Value::Object(js_order_own_keys(merged)),
            );
        } else {
            assign(
                &mut relations_select_fields,
                flat_field.name.clone(),
                Value::Object(relation_field_select_fields),
            );
        }
    }

    Ok(js_order_own_keys(relations_select_fields))
}

/// `computeMaxFieldCountPerRecord`: the selected leaf fields, a relation counting as its own selection multiplied by
/// the per-parent limit for to-many relations (1 for to-one). `record_limit_per_one_to_many_relation` is a JS
/// number (`None`: `undefined`, which multiplies to NaN).
pub fn compute_max_field_count_per_record(
    select: &Map<String, Value>,
    relations: &Map<String, Value>,
    flat_object_metadata: &TailObject,
    flat_object_metadata_maps: &HashMap<String, TailObject>,
    flat_field_metadata_maps: &HashMap<String, TailField>,
    record_limit_per_one_to_many_relation: Option<f64>,
) -> Result<f64, GqlError> {
    let limit = record_limit_per_one_to_many_relation.unwrap_or(f64::NAN);
    let mut field_count = select.len() as f64 - relations.len() as f64;

    for (relation_name, nested_relations) in relations {
        let field_maps = build_field_maps(flat_field_metadata_maps, flat_object_metadata)?;
        let relation_field = match lookup(&field_maps.field_id_by_name, relation_name) {
            Some(MapEntry::Id(id)) => flat_field_metadata_maps.get(id),
            _ => None,
        }
        .ok_or_else(entity_not_found)?;

        let relation_select = select.get(relation_name);
        let (Some(Value::Object(relation_select)), Value::Object(nested_relations)) =
            (relation_select, nested_relations)
        else {
            continue;
        };
        if !relation_field.is_morph_or_relation() {
            continue;
        }

        let multiplier =
            if settings_relation_type(relation_field)?.as_deref() == Some("ONE_TO_MANY") {
                limit
            } else {
                1.0
            };
        let target = relation_field
            .relation_target_object_metadata_id
            .as_deref()
            .and_then(|id| flat_object_metadata_maps.get(id))
            .ok_or_else(entity_not_found)?;
        field_count += multiplier
            * compute_max_field_count_per_record(
                relation_select,
                nested_relations,
                target,
                flat_object_metadata_maps,
                flat_field_metadata_maps,
                record_limit_per_one_to_many_relation,
            )?;
    }

    Ok(field_count)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tail_metadata::TailMetadata;
    use serde_json::json;

    // ---- build-field-selection.util.spec.ts: 15 cases -------------------------------------------------------------

    fn spec_field(id: &str, name: &str, field_type: &str, settings: Value) -> Value {
        json!({"id": id, "name": name, "type": field_type, "universalIdentifier": id, "settings": settings, "morphId": null})
    }

    /// `buildFlatObjectMetadata` of the spec: object-id / testObject, label and image identifiers are random uuids.
    fn spec_selection(
        fields: Vec<Value>,
        unreadable: &[&str],
        object_overrides: Value,
        only_label: bool,
    ) -> Map<String, Value> {
        let ids: Vec<Value> = fields.iter().map(|f| f["id"].clone()).collect();
        let mut object = json!({"id": "object-id", "nameSingular": "testObject", "fieldIds": ids,
            "labelIdentifierFieldMetadataId": "random-label-uuid", "imageIdentifierFieldMetadataId": "random-image-uuid"});
        if let (Value::Object(target), Value::Object(more)) = (&mut object, object_overrides) {
            target.extend(more);
        }
        let metadata = TailMetadata::from_flat(std::slice::from_ref(&object), &fields);
        let object = &metadata.objects["object-id"];
        let flat_fields =
            find_many_flat_entity_by_id_or_throw(&object.field_ids, &metadata.fields).unwrap();
        let unreadable: HashSet<String> = unreadable.iter().map(|id| id.to_string()).collect();
        build_field_selection(&unreadable, object, &flat_fields, only_label).unwrap()
    }

    fn text(id: &str, name: &str) -> Value {
        spec_field(id, name, "TEXT", Value::Null)
    }

    fn selection_value(map: Map<String, Value>) -> Value {
        Value::Object(map)
    }

    #[test]
    fn should_return_all_fields_as_selectable_when_no_restrictions() {
        let result = spec_selection(
            vec![text("field-1", "name"), text("field-2", "email")],
            &[],
            json!({}),
            false,
        );
        assert_eq!(
            selection_value(result),
            json!({"name": true, "email": true})
        );
    }

    #[test]
    fn should_not_return_restricted_fields() {
        let result = spec_selection(
            vec![text("field-1", "name"), text("field-2", "email")],
            &["field-2"],
            json!({}),
            false,
        );
        assert_eq!(selection_value(result), json!({"name": true}));
    }

    fn full_name_selection() -> Value {
        json!({"firstName": true, "lastName": true})
    }

    #[test]
    fn should_create_nested_objects_for_composite_fields() {
        let result = spec_selection(
            vec![
                text("field-1", "name"),
                spec_field("field-2", "fullName", "FULL_NAME", Value::Null),
                spec_field("field-3", "domainName", "LINKS", Value::Null),
            ],
            &[],
            json!({}),
            false,
        );
        assert_eq!(
            selection_value(result),
            json!({"name": true, "fullName": full_name_selection(),
                   "domainName": {"primaryLinkLabel": true, "primaryLinkUrl": true, "secondaryLinks": true}})
        );
    }

    #[test]
    fn should_restrict_all_sub_fields_when_composite_field_is_restricted() {
        let result = spec_selection(
            vec![
                text("field-1", "name"),
                spec_field("field-2", "fullName", "FULL_NAME", Value::Null),
            ],
            &["field-2"],
            json!({}),
            false,
        );
        assert_eq!(selection_value(result), json!({"name": true}));
    }

    #[test]
    fn should_handle_mixed_regular_and_composite_fields_with_restrictions() {
        let result = spec_selection(
            vec![
                text("field-1", "name"),
                text("field-2", "email"),
                spec_field("field-3", "fullName", "FULL_NAME", Value::Null),
                spec_field("field-4", "address", "ADDRESS", Value::Null),
            ],
            &["field-2", "field-4"],
            json!({}),
            false,
        );
        assert_eq!(
            selection_value(result),
            json!({"name": true, "fullName": full_name_selection()})
        );
    }

    #[test]
    fn should_only_return_label_identifier_id_and_image_identifier_fields_when_flag_is_true() {
        let result = spec_selection(
            vec![
                spec_field("field-id", "id", "UUID", Value::Null),
                text("field-1", "name"),
                text("field-2", "email"),
                spec_field("field-3", "domainName", "LINKS", Value::Null),
            ],
            &[],
            json!({"labelIdentifierFieldMetadataId": "field-1", "imageIdentifierFieldMetadataId": "field-3"}),
            true,
        );
        assert_eq!(
            selection_value(result),
            json!({"id": true, "name": true,
                   "domainName": {"primaryLinkLabel": true, "primaryLinkUrl": true, "secondaryLinks": true}})
        );
    }

    #[test]
    fn should_include_domain_name_for_company_objects_even_if_not_image_identifier() {
        let result = spec_selection(
            vec![
                spec_field("field-id", "id", "UUID", Value::Null),
                text("field-1", "name"),
                spec_field("field-2", "domainName", "LINKS", Value::Null),
                text("field-3", "email"),
            ],
            &[],
            json!({"nameSingular": "company", "labelIdentifierFieldMetadataId": "field-1"}),
            true,
        );
        assert_eq!(
            selection_value(result),
            json!({"id": true, "name": true,
                   "domainName": {"primaryLinkLabel": true, "primaryLinkUrl": true, "secondaryLinks": true}})
        );
    }

    #[test]
    fn should_respect_restrictions_even_with_only_use_label_identifier_fields_flag() {
        let result = spec_selection(
            vec![
                spec_field("field-id", "id", "UUID", Value::Null),
                text("field-1", "name"),
                text("field-2", "email"),
            ],
            &["field-1"],
            json!({"labelIdentifierFieldMetadataId": "field-1"}),
            true,
        );
        assert_eq!(selection_value(result), json!({"id": true}));
    }

    #[test]
    fn should_return_join_column_name_for_many_to_one_relations() {
        let result = spec_selection(
            vec![
                text("field-1", "name"),
                spec_field(
                    "field-2",
                    "company",
                    "RELATION",
                    json!({"relationType": "MANY_TO_ONE", "joinColumnName": "companyId"}),
                ),
            ],
            &[],
            json!({}),
            false,
        );
        assert_eq!(
            selection_value(result),
            json!({"name": true, "companyId": true})
        );
    }

    #[test]
    fn should_not_return_join_column_if_relation_field_is_restricted() {
        let result = spec_selection(
            vec![
                text("field-1", "name"),
                spec_field(
                    "field-2",
                    "company",
                    "RELATION",
                    json!({"relationType": "MANY_TO_ONE", "joinColumnName": "companyId"}),
                ),
            ],
            &["field-2"],
            json!({}),
            false,
        );
        assert_eq!(selection_value(result), json!({"name": true}));
    }

    #[test]
    fn should_include_one_to_many_relation_fields_as_regular_fields() {
        let result = spec_selection(
            vec![
                text("field-1", "name"),
                spec_field(
                    "field-2",
                    "people",
                    "RELATION",
                    json!({"relationType": "ONE_TO_MANY"}),
                ),
            ],
            &[],
            json!({}),
            false,
        );
        assert_eq!(
            selection_value(result),
            json!({"name": true, "people": true})
        );
    }

    #[test]
    fn should_compute_join_column_name_for_many_to_one_relations_without_join_column_name_in_settings(
    ) {
        let result = spec_selection(
            vec![
                text("field-1", "name"),
                spec_field(
                    "field-2",
                    "company",
                    "RELATION",
                    json!({"relationType": "MANY_TO_ONE"}),
                ),
            ],
            &[],
            json!({}),
            false,
        );
        assert_eq!(
            selection_value(result),
            json!({"name": true, "companyId": true})
        );
    }

    #[test]
    fn should_handle_empty_field_list() {
        assert_eq!(
            selection_value(spec_selection(vec![], &[], json!({}), false)),
            json!({})
        );
    }

    #[test]
    fn should_handle_all_fields_restricted() {
        let result = spec_selection(
            vec![text("field-1", "name"), text("field-2", "email")],
            &["field-1", "field-2"],
            json!({}),
            false,
        );
        assert_eq!(selection_value(result), json!({}));
    }

    #[test]
    fn should_keep_fields_readable_despite_an_update_restriction() {
        let result = spec_selection(
            vec![text("field-1", "name"), text("field-2", "email")],
            &["field-2"],
            json!({}),
            false,
        );
        assert_eq!(selection_value(result), json!({"name": true}));
    }

    // ---- build-relation-selection-from-depth.util.spec.ts: 2 cases ------------------------------------------------

    fn relation_spec(depth: f64) -> Value {
        fn field(
            id: &str,
            name: &str,
            field_type: &str,
            target: Option<&str>,
            relation_type: Option<&str>,
        ) -> Value {
            json!({"id": id, "universalIdentifier": id, "applicationId": "application-id", "workspaceId": "workspace-id",
                   "type": field_type, "morphId": null, "name": name,
                   "settings": relation_type.map(|t| json!({"relationType": t})), "relationTargetObjectMetadataId": target})
        }
        fn object(id: &str, name_singular: &str, universal: &str, field_ids: &[&str]) -> Value {
            json!({"id": id, "universalIdentifier": universal, "applicationId": "application-id", "workspaceId": "workspace-id",
                   "fieldIds": field_ids, "nameSingular": name_singular,
                   "labelIdentifierFieldMetadataId": null, "imageIdentifierFieldMetadataId": null})
        }
        let objects = vec![
            object(
                "opportunity-object-id",
                "opportunity",
                "opportunity-object-id",
                &[
                    "opportunity-name",
                    "opportunity-company",
                    "opportunity-timeline-activities",
                ],
            ),
            object(
                "company-object-id",
                "company",
                "company-object-id",
                &[
                    "company-name",
                    "company-account-owner",
                    "company-timeline-activities",
                ],
            ),
            object(
                "person-object-id",
                "person",
                "person-object-id",
                &["person-name"],
            ),
            object(
                "timeline-activity-object-id",
                "timelineActivity",
                TIMELINE_ACTIVITY_UNIVERSAL_IDENTIFIER,
                &["timeline-activity-happens-at"],
            ),
        ];
        let fields = vec![
            field("opportunity-name", "name", "TEXT", None, None),
            field(
                "opportunity-company",
                "company",
                "RELATION",
                Some("company-object-id"),
                Some("MANY_TO_ONE"),
            ),
            field(
                "opportunity-timeline-activities",
                "timelineActivities",
                "RELATION",
                Some("timeline-activity-object-id"),
                Some("ONE_TO_MANY"),
            ),
            field("company-name", "name", "TEXT", None, None),
            field(
                "company-account-owner",
                "accountOwner",
                "RELATION",
                Some("person-object-id"),
                Some("MANY_TO_ONE"),
            ),
            field("person-name", "name", "TEXT", None, None),
            field(
                "company-timeline-activities",
                "timelineActivities",
                "RELATION",
                Some("timeline-activity-object-id"),
                Some("ONE_TO_MANY"),
            ),
            field(
                "timeline-activity-happens-at",
                "happensAt",
                "DATE_TIME",
                None,
                None,
            ),
        ];
        json!({"objects": objects, "fields": fields, "depth": depth})
    }

    fn relation_selection(depth: f64) -> Value {
        let spec = relation_spec(depth);
        let objects: Vec<Value> = spec["objects"].as_array().unwrap().clone();
        let fields: Vec<Value> = spec["fields"].as_array().unwrap().clone();
        let metadata = TailMetadata::from_flat(&objects, &fields);
        let opportunity = &metadata.objects["opportunity-object-id"];
        let flat_fields: Vec<&TailField> = fields
            .iter()
            .filter(|f| {
                opportunity
                    .field_ids
                    .contains(&f["id"].as_str().unwrap().to_string())
            })
            .map(|f| &metadata.fields[f["id"].as_str().unwrap()])
            .collect();
        let readable: HashSet<String> = metadata.objects.keys().cloned().collect();
        let unreadable = HashSet::new();
        let context = RelationSelectionContext {
            flat_object_metadata_maps: &metadata.objects,
            flat_field_metadata_maps: &metadata.fields,
            unreadable_field_metadata_ids: &unreadable,
            readable_object_metadata_ids: &readable,
            only_use_label_identifier_fields_in_relations: false,
            recurse_into_junction_table_relations: false,
        };
        Value::Object(
            build_relation_selection_from_depth(&context, &flat_fields, Some(depth), false)
                .unwrap(),
        )
    }

    #[test]
    fn should_expand_relations_but_not_timeline_activities_at_depth_1() {
        assert_eq!(
            relation_selection(1.0),
            json!({"company": {"name": true, "accountOwnerId": true, "timelineActivities": true}})
        );
    }

    #[test]
    fn should_expand_nested_relations_but_not_their_timeline_activities_at_depth_2() {
        assert_eq!(
            relation_selection(2.0),
            json!({"company": {"name": true, "accountOwnerId": true, "timelineActivities": true, "accountOwner": {"name": true}}})
        );
    }

    // ---- compute-default-field-names-to-select.util.spec.ts: 4 cases ---------------------------------------------

    fn spec_wide_fields() -> Vec<ReadableField> {
        [
            ("zCustom", true),
            ("aCustom", true),
            ("position", false),
            ("zStandard", false),
            ("deletedAt", false),
            ("avatarUrl", false),
            ("updatedAt", false),
            ("aStandard", false),
            ("createdAt", false),
            ("name", false),
            ("id", false),
        ]
        .iter()
        .map(|(name, custom)| ReadableField {
            id: format!("{name}-id"),
            application_id: Some(
                if *custom {
                    "custom-application-id"
                } else {
                    "standard-application-id"
                }
                .to_string(),
            ),
            name: name.to_string(),
        })
        .collect()
    }

    fn spec_object(label: Option<&str>, image: Option<&str>, uid: &str) -> DefaultFieldsObject {
        DefaultFieldsObject {
            label_identifier_field_metadata_id: label.map(|name| format!("{name}-id")),
            image_identifier_field_metadata_id: image.map(|name| format!("{name}-id")),
            application_id: Some("standard-application-id".to_string()),
            application_universal_identifier: Some(uid.to_string()),
        }
    }

    #[test]
    fn should_not_restrict_the_selection_when_the_object_has_at_most_the_maximum_number_of_fields()
    {
        let fields = spec_wide_fields();
        let result = compute_default_field_names_to_select(
            &spec_object(None, None, TWENTY_STANDARD_APPLICATION_UNIVERSAL_IDENTIFIER),
            &fields,
            Some(fields.len() as f64),
        );
        let expected: Vec<String> = fields.iter().map(|f| f.name.clone()).collect();
        assert_eq!(result, expected);
    }

    #[test]
    fn should_order_the_capped_field_set_by_priority_then_standard_before_custom_fields() {
        let fields = spec_wide_fields();
        let result = compute_default_field_names_to_select(
            &spec_object(
                Some("name"),
                Some("avatarUrl"),
                TWENTY_STANDARD_APPLICATION_UNIVERSAL_IDENTIFIER,
            ),
            &fields,
            Some(fields.len() as f64 - 1.0),
        );
        assert_eq!(
            result,
            [
                "id",
                "name",
                "avatarUrl",
                "createdAt",
                "updatedAt",
                "deletedAt",
                "position",
                "aStandard",
                "zStandard",
                "aCustom"
            ]
        );
    }

    #[test]
    fn should_treat_every_field_as_custom_on_a_custom_object() {
        let result = compute_default_field_names_to_select(
            &spec_object(None, None, "custom-application-universal-id"),
            &spec_wide_fields(),
            Some(6.0),
        );
        assert_eq!(
            result,
            [
                "id",
                "createdAt",
                "updatedAt",
                "deletedAt",
                "position",
                "aCustom"
            ]
        );
    }

    #[test]
    fn keeps_identifier_priority_when_the_identifier_is_also_a_system_field() {
        let result = compute_default_field_names_to_select(
            &spec_object(
                Some("position"),
                Some("position"),
                TWENTY_STANDARD_APPLICATION_UNIVERSAL_IDENTIFIER,
            ),
            &spec_wide_fields(),
            Some(3.0),
        );
        assert_eq!(result, ["id", "position", "createdAt"]);
    }

    // ---- compute-max-field-count-per-record.util.spec.ts: 7 cases -----------------------------------------------

    fn max_spec() -> TailMetadata {
        let fields = vec![
            json!({"id": "company-people-id", "universalIdentifier": "company-people", "objectMetadataId": "company", "type": "RELATION", "name": "people",
                   "settings": {"relationType": "ONE_TO_MANY"}, "relationTargetObjectMetadataId": "person"}),
            json!({"id": "person-company-id", "universalIdentifier": "person-company", "objectMetadataId": "person", "type": "RELATION", "name": "company",
                   "settings": {"relationType": "MANY_TO_ONE"}, "relationTargetObjectMetadataId": "company"}),
        ];
        let objects = vec![
            json!({"id": "company", "universalIdentifier": "company", "nameSingular": "company", "fieldIds": ["company-people-id"]}),
            json!({"id": "person", "universalIdentifier": "person", "nameSingular": "person", "fieldIds": ["person-company-id"]}),
        ];
        TailMetadata::from_flat(&objects, &fields)
    }

    fn compute_for(object: &str, select: Value, relations: Value, limit: f64) -> f64 {
        let metadata = max_spec();
        compute_max_field_count_per_record(
            select.as_object().unwrap(),
            relations.as_object().unwrap(),
            &metadata.objects[object],
            &metadata.objects,
            &metadata.fields,
            Some(limit),
        )
        .unwrap()
    }

    #[test]
    fn should_count_each_selected_field_of_the_record() {
        assert_eq!(
            compute_for(
                "company",
                json!({"id": true, "name": true}),
                json!({}),
                60.0
            ),
            2.0
        );
    }

    #[test]
    fn should_count_nothing_when_no_field_is_selected() {
        assert_eq!(compute_for("company", json!({}), json!({}), 60.0), 0.0);
    }

    #[test]
    fn should_add_the_fields_of_a_to_one_relation_once() {
        assert_eq!(
            compute_for(
                "person",
                json!({"id": true, "company": {"id": true, "name": true}}),
                json!({"company": {}}),
                60.0
            ),
            3.0
        );
    }

    #[test]
    fn should_multiply_the_fields_of_a_one_to_many_relation_by_its_limit() {
        assert_eq!(
            compute_for(
                "company",
                json!({"id": true, "people": {"id": true}}),
                json!({"people": {}}),
                60.0
            ),
            61.0
        );
    }

    #[test]
    fn should_multiply_fields_nested_under_a_one_to_many_relation_by_its_limit() {
        assert_eq!(
            compute_for(
                "company",
                json!({"id": true, "people": {"id": true, "company": {"id": true, "name": true}}}),
                json!({"people": {"company": {}}}),
                60.0
            ),
            181.0
        );
    }

    #[test]
    fn should_use_the_given_one_to_many_limit() {
        assert_eq!(
            compute_for(
                "company",
                json!({"id": true, "people": {"id": true}}),
                json!({"people": {}}),
                5.0
            ),
            6.0
        );
    }

    #[test]
    fn should_count_no_one_to_many_record_when_the_limit_is_zero() {
        assert_eq!(
            compute_for(
                "company",
                json!({"id": true, "people": {"id": true}}),
                json!({"people": {}}),
                0.0
            ),
            1.0
        );
    }

    // ---- own -------------------------------------------------------------------------------------------------------

    #[test]
    fn constants_and_short_inputs() {
        assert_eq!(REST_API_DEFAULT_MAX_FIELDS, 200);
        assert_eq!(MAX_SELECTION_DEPTH, 2);
        assert!(compute_default_field_names_to_select(
            &DefaultFieldsObject::default(),
            &[],
            Some(0.0)
        )
        .is_empty());
        assert!(
            compute_default_field_names_to_select(&DefaultFieldsObject::default(), &[], None)
                .is_empty()
        );
        let one = [ReadableField {
            id: "a".into(),
            application_id: None,
            name: "a".into(),
        }];
        assert_eq!(
            compute_default_field_names_to_select(&DefaultFieldsObject::default(), &one, Some(5.0)),
            ["a"]
        );
    }

    fn fixture_metadata(fixtures: &Option<Value>) -> TailMetadata {
        let flat = &fixtures.as_ref().expect("fixtures")["sel"];
        TailMetadata::from_flat(
            flat["flatObjectMetadatas"]
                .as_array()
                .map_or(&[][..], Vec::as_slice),
            flat["flatFieldMetadatas"]
                .as_array()
                .map_or(&[][..], Vec::as_slice),
        )
    }

    #[test]
    fn golden_selected_fields_default() {
        use crate::golden::{self, clean, key_order_eq, num, Outcome};

        let golden = golden::load(include_str!(
            "../../../contract/js-golden/selected-fields-default.json"
        ));
        let metadata = fixture_metadata(&golden.fixtures);
        let mut order_checked = 0usize;
        let thrown = |error: &GqlError| Outcome::Throws {
            message: error.message().to_string(),
            code: error.code().map(String::from),
            // FlatEntityMapsException carries STANDARD_ERROR_MESSAGE as its user-friendly text
            user_friendly_message: match error {
                GqlError::FlatEntityMaps { .. } => Some("An error occurred.".to_string()),
                _ => None,
            },
        };
        let strings = |value: &Value| -> HashSet<String> {
            value
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|id| id.as_str().map(String::from))
                .collect()
        };
        let ids = |value: &Value| -> Vec<String> {
            value
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|id| id.as_str().map(String::from))
                .collect()
        };
        // a number that may be tagged (NaN, Infinity) or `undefined` / `null` (None)
        let number = |value: &Value| -> Option<f64> {
            if value.is_null() || golden::tag(value) == Some("undefined") {
                None
            } else {
                golden::as_f64_tagged(value)
            }
        };
        let optional_string =
            |value: &Value| -> Option<String> { value.as_str().map(String::from) };

        let stats = golden::replay("selected-fields-default", &golden, |row| {
            let function = row.function.as_deref().unwrap_or_default();
            let text = |key: &str| row.input[key].as_str().unwrap_or_default().to_string();
            match function {
                "findManyFlatEntityByIdInFlatEntityMapsOrThrow" => {
                    match find_many_flat_entity_by_id_or_throw(
                        &ids(&row.input["ids"]),
                        &metadata.fields,
                    ) {
                        Ok(fields) => Outcome::Output(json!(fields
                            .iter()
                            .map(|f| f.id.clone())
                            .collect::<Vec<_>>())),
                        Err(error) => thrown(&error),
                    }
                }
                "buildFieldSelection" => {
                    let inline;
                    let object = if row.input["object"].is_object() {
                        inline = TailMetadata::from_flat(
                            &[clean(&row.input["object"]).unwrap().unwrap()],
                            &[],
                        );
                        inline.objects.values().next().expect("one object")
                    } else {
                        &metadata.objects[&text("object")]
                    };
                    let flat_fields = match find_many_flat_entity_by_id_or_throw(
                        &ids(&row.input["fieldIds"]),
                        &metadata.fields,
                    ) {
                        Ok(fields) => fields,
                        Err(error) => return thrown(&error),
                    };
                    match build_field_selection(
                        &strings(&row.input["unreadable"]),
                        object,
                        &flat_fields,
                        row.input["onlyLabel"] == json!(true),
                    ) {
                        Ok(map) => {
                            let got = golden::without_new_parts(&Value::Object(map));
                            if let Some(expected) = &row.output {
                                if !key_order_eq(expected, &got) {
                                    return Outcome::Unsupported("KEY ORDER differs".into());
                                }
                                order_checked += 1;
                            }
                            Outcome::Output(got)
                        }
                        Err(error) => thrown(&error),
                    }
                }
                "computeDefaultFieldNamesToSelect" => {
                    let o = &row.input["object"];
                    let object = DefaultFieldsObject {
                        label_identifier_field_metadata_id: optional_string(
                            &o["labelIdentifierFieldMetadataId"],
                        ),
                        image_identifier_field_metadata_id: optional_string(
                            &o["imageIdentifierFieldMetadataId"],
                        ),
                        application_id: optional_string(&o["applicationId"]),
                        application_universal_identifier: optional_string(
                            &o["applicationUniversalIdentifier"],
                        ),
                    };
                    let fields: Vec<ReadableField> = row.input["fields"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .map(|f| ReadableField {
                            id: f["id"].as_str().unwrap_or_default().to_string(),
                            application_id: optional_string(&f["applicationId"]),
                            name: f["name"].as_str().unwrap_or_default().to_string(),
                        })
                        .collect();
                    Outcome::Output(json!(compute_default_field_names_to_select(
                        &object,
                        &fields,
                        number(&row.input["max"])
                    )))
                }
                "buildRelationSelectionFromDepth" => {
                    let object = &metadata.objects[&text("object")];
                    let flat_fields: Vec<&TailField> = metadata
                        .fields
                        .values()
                        .filter(|f| object.field_ids.contains(&f.id))
                        .collect();
                    // `flatFields` keeps the field-list order of the object
                    let flat_fields: Vec<&TailField> = object
                        .field_ids
                        .iter()
                        .filter_map(|id| flat_fields.iter().find(|f| &f.id == id).copied())
                        .collect();
                    let unreadable = strings(&row.input["unreadable"]);
                    let readable = strings(&row.input["readableObjects"]);
                    let context = RelationSelectionContext {
                        flat_object_metadata_maps: &metadata.objects,
                        flat_field_metadata_maps: &metadata.fields,
                        unreadable_field_metadata_ids: &unreadable,
                        readable_object_metadata_ids: &readable,
                        only_use_label_identifier_fields_in_relations: row.input["onlyLabel"]
                            == json!(true),
                        recurse_into_junction_table_relations: row.input["recurseJunction"]
                            == json!(true),
                    };
                    match build_relation_selection_from_depth(
                        &context,
                        &flat_fields,
                        number(&row.input["depth"]),
                        row.input["junction"] == json!(true),
                    ) {
                        Ok(map) => {
                            let got = golden::without_new_parts(&Value::Object(map));
                            if let Some(expected) = &row.output {
                                if !key_order_eq(expected, &got) {
                                    return Outcome::Unsupported("KEY ORDER differs".into());
                                }
                                order_checked += 1;
                            }
                            Outcome::Output(got)
                        }
                        Err(error) => thrown(&error),
                    }
                }
                "computeMaxFieldCountPerRecord" => {
                    let object = &metadata.objects[&text("object")];
                    let (Ok(Some(select)), Ok(Some(relations))) =
                        (clean(&row.input["select"]), clean(&row.input["relations"]))
                    else {
                        return Outcome::Unsupported("select / relations".into());
                    };
                    match compute_max_field_count_per_record(
                        select.as_object().expect("object"),
                        relations.as_object().expect("object"),
                        object,
                        &metadata.objects,
                        &metadata.fields,
                        number(&row.input["limit"]),
                    ) {
                        Ok(count) => Outcome::Output(num(count)),
                        Err(error) => thrown(&error),
                    }
                }
                "getIsFlatFieldAJoinColumn" | "getIsFlatFieldAJunctionRelationField" => {
                    // the raw (tagged) field: `'junctionTargetFieldId' in settings` is true for an undefined value
                    let field = TailMetadata::from_flat(&[], &[row.input["field"].clone()]);
                    let field = field.fields.values().next().expect("one field");
                    Outcome::Output(json!(if function == "getIsFlatFieldAJoinColumn" {
                        get_is_flat_field_a_join_column(field)
                    } else {
                        get_is_flat_field_a_junction_relation_field(field)
                    }))
                }
                "isRelationTargetExcludedFromSelection" => {
                    Outcome::Output(json!(is_relation_target_excluded_from_selection(
                        row.input["object"]["universalIdentifier"].as_str()
                    )))
                }
                "checkIfFieldIsLabelIdentifier" | "checkIfFieldIsImageIdentifier" => {
                    let field_id = row.input["field"].get("id").and_then(Value::as_str);
                    let field_name = row.input["field"]["name"].as_str().unwrap_or_default();
                    let object = &row.input["object"];
                    // an `undefined` member is the tag: it is absent
                    let member = |key: &str| object.get(key).filter(|v| golden::tag(v).is_none());
                    Outcome::Output(json!(if function == "checkIfFieldIsLabelIdentifier" {
                        check_if_field_is_label_identifier(
                            field_id,
                            field_name,
                            member("labelIdentifierFieldMetadataId"),
                        )
                    } else {
                        check_if_field_is_image_identifier(
                            field_id,
                            field_name,
                            object["nameSingular"].as_str().unwrap_or_default(),
                            member("imageIdentifierFieldMetadataId"),
                        )
                    }))
                }
                "constants" => {
                    Outcome::Output(json!([MAX_SELECTION_DEPTH, REST_API_DEFAULT_MAX_FIELDS]))
                }
                other => Outcome::Unsupported(format!("function {other}")),
            }
        });
        assert_eq!(stats.replayed, 2160, "every row replayed ({stats:?})");
        assert_eq!(stats.not_expressible + stats.optional_skipped, 0);
        assert!(
            order_checked >= 900,
            "key order compared on {order_checked} rows"
        );
    }
}
