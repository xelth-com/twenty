//! Q-034 `duplicate_detection`: what `findDuplicates` needs.
//!
//! Ports
//! - `engine/api/utils/build-duplicate-conditions.util.ts` -> [`build_duplicate_conditions`],
//! - `engine/twenty-orm/utils/format-data.util.ts` -> [`format_data`] (with `formatCompositeField`),
//! - `engine/twenty-orm/utils/get-composite-field-metadata-collection.ts` -> [`get_composite_field_metadata_collection`],
//! - from `engine/twenty-orm/utils/format-result.util.ts` ONLY `getCompositeFieldMetadataMap` ->
//!   [`get_composite_field_metadata_map`] (and its helper `getCompositeFieldMetadataMapFromCollection`); the rest
//!   of that file (`formatResult` and its helpers) is left out by the queue,
//! - `engine/twenty-orm/utils/get-field-metadata-id-to-column-names-map.util.ts` ->
//!   [`get_field_metadata_id_to_column_names_map`] together with
//!   `metadata-modules/flat-field-metadata/utils/process-field-metadata-for-column-name-mapping.util.ts` (the
//!   processor callbacks are inlined) and `extract-graphql-relation-field-names.util.ts`,
//! - `engine/api/utils/get-all-selectable-column-names.util.ts` -> [`get_all_selectable_column_names`],
//! - `engine/api/common/common-query-runners/utils/build-duplicate-source-columns-to-select.util.ts` ->
//!   [`build_duplicate_source_columns_to_select`].
//!
//! # Parameters instead of config and maps
//!
//! `settings.minLengthOfStringForDuplicateCheck` (3 upstream, `engine/constants/settings/index.ts:13`) is the
//! parameter `min_length_of_string_for_duplicate_check`; `flatObjectMetadata.duplicateCriteria` is a separate
//! `Option<&[Vec<String>]>` (null / undefined are `None`); the `FlatEntityMaps` are `HashMap<id, field>` as in
//! Q-032 (an id the maps cannot resolve is missing). Maps and `Object.fromEntries` results are ordered
//! `Vec`s: an existing key keeps its first position and takes the later value.
//!
//! # JS semantics reproduced (golden rows of `duplicate-detection.json`)
//!
//! `value && value.length >= 3`: truthiness, then the `length` of a string (UTF-16 units), an array, or an object
//! with a numeric own `length` member, compared as numbers; `JSON.parse` of a RAW_JSON string
//! ([`crate::rich_text_support::js_json_parse`], declared differences: lone surrogate escapes, numbers beyond the
//! double range, nesting over 1000; a failed parse is reported as the constant message `SyntaxError:
//! JSON.parse`, V8's text is not reproduced); `Object.entries` of a record (string: characters; number, boolean:
//! none); the thrown `FlatEntityMapsException` (`Could not find flat entity in maps`, code ENTITY_NOT_FOUND, user
//! message STANDARD_ERROR_MESSAGE).
//!
//! Not covered: a `length` member that is not a number, `value.length` of function values, `Object.prototype`
//! member names as record keys or column names, integer-like column names (JS orders them first in an object),
//! `formatCompositeField` of a function value (`fn.name` is defined in JS), `PermissionsException`
//! COMPOSITE_TYPE_NOT_FOUND (unreachable: every composite type has a definition).

use crate::composite_type_definitions::{composite_type_definition, CompositeProperty};
use crate::filter_arg_processor::{lookup, MapEntry, PROTOTYPE_ID_MESSAGE};
use crate::merge_field_values::{MergeError, MergeValue};
use crate::port_errors::STANDARD_ERROR_MESSAGE;
use crate::port_metadata::{
    build_field_maps_from_object_metadata, PortFieldMetadata, PortObjectMetadata, RelationType,
};
use crate::record_update_merge::{build_object, own_entries};
use crate::rich_text_support::js_json_parse;
use crate::shared_basics::{capitalize, pascal_case};
use crm_core::metadata::FieldType;
use std::collections::HashMap;

/// What these functions raise.
#[derive(Debug, Clone, PartialEq)]
pub enum DuplicateDetectionError {
    /// A plain JS `Error` (or the constant JSON.parse SyntaxError text), or a V8 `TypeError`.
    Error(MergeError),
    /// `FlatEntityMapsException` ENTITY_NOT_FOUND.
    EntityNotFound,
}

impl DuplicateDetectionError {
    pub fn message(&self) -> &str {
        match self {
            DuplicateDetectionError::Error(error) => &error.message,
            DuplicateDetectionError::EntityNotFound => "Could not find flat entity in maps",
        }
    }

    pub fn code(&self) -> Option<&'static str> {
        match self {
            DuplicateDetectionError::Error(_) => None,
            DuplicateDetectionError::EntityNotFound => Some("ENTITY_NOT_FOUND"),
        }
    }

    pub fn user_friendly_message(&self) -> Option<&'static str> {
        match self {
            DuplicateDetectionError::Error(_) => None,
            DuplicateDetectionError::EntityNotFound => Some(STANDARD_ERROR_MESSAGE),
        }
    }
}

impl From<MergeError> for DuplicateDetectionError {
    fn from(error: MergeError) -> Self {
        DuplicateDetectionError::Error(error)
    }
}

const JSON_PARSE_ERROR: &str = "SyntaxError: JSON.parse";

fn plain_error(message: String) -> DuplicateDetectionError {
    DuplicateDetectionError::Error(MergeError {
        class: "Error",
        message,
    })
}

/// `new Map` / `Object.fromEntries` assignment: overwrite in place or append.
fn assign<T>(entries: &mut Vec<(String, T)>, key: &str, value: T) {
    match entries.iter_mut().find(|(existing, _)| existing == key) {
        Some(slot) => slot.1 = value,
        None => entries.push((key.to_string(), value)),
    }
}

// ---- getCompositeFieldMetadataCollection / Map ---------------------------------------------------------------------

/// `getFlatFieldsFromFlatObjectMetadata` filtered to composite types: `fieldIds` order, unresolvable ids dropped,
/// morph relation heads removed.
pub fn get_composite_field_metadata_collection<'a>(
    flat_object_metadata: &PortObjectMetadata,
    fields_by_id: &'a HashMap<String, PortFieldMetadata>,
) -> Vec<&'a PortFieldMetadata> {
    flat_object_metadata
        .field_ids
        .iter()
        .filter_map(|id| fields_by_id.get(id))
        .filter(|field| !field.is_morph_relation_head())
        .filter(|field| field.field_type.is_composite())
        .collect()
}

/// A value of `getCompositeFieldMetadataMap`: `{ parentField, ...compositeProperty }`.
#[derive(Debug, Clone)]
pub struct CompositeColumnEntry {
    pub parent_field: String,
    pub property: &'static CompositeProperty,
}

/// `getCompositeFieldMetadataMap`: flat composite column name (`<field><PascalCase(sub-field)>`) -> parent field
/// and property, in `fieldIds` then property order.
pub fn get_composite_field_metadata_map(
    flat_object_metadata: &PortObjectMetadata,
    fields_by_id: &HashMap<String, PortFieldMetadata>,
) -> Vec<(String, CompositeColumnEntry)> {
    let mut map: Vec<(String, CompositeColumnEntry)> = Vec::new();
    for field in get_composite_field_metadata_collection(flat_object_metadata, fields_by_id) {
        let Some(composite_type) = composite_type_definition(&field.field_type) else {
            continue;
        };
        for property in composite_type.properties {
            assign(
                &mut map,
                &format!("{}{}", field.name, pascal_case(property.name)),
                CompositeColumnEntry {
                    parent_field: field.name.clone(),
                    property,
                },
            );
        }
    }
    map
}

// ---- formatData ----------------------------------------------------------------------------------------------------

/// `formatFieldMetadataValue`: a RAW_JSON string is `JSON.parse`d.
fn format_field_metadata_value(
    value: &MergeValue,
    field_type: &FieldType,
) -> Result<MergeValue, DuplicateDetectionError> {
    if *field_type == FieldType::RawJson {
        if let MergeValue::String(text) = value {
            return match js_json_parse(text) {
                Some(parsed) => Ok(MergeValue::from(&parsed)),
                None => Err(plain_error(JSON_PARSE_ERROR.to_string())),
            };
        }
    }
    Ok(value.clone())
}

/// `formatCompositeField`: `<field><Capitalised sub-field>` for every property the value holds (`!== undefined`).
fn format_composite_field(
    value: &MergeValue,
    field: &PortFieldMetadata,
) -> Result<Vec<(String, MergeValue)>, DuplicateDetectionError> {
    let Some(composite_type) = composite_type_definition(&field.field_type) else {
        return Err(plain_error(format!(
            "Composite type definition not found for type: {}",
            field.field_type.as_upstream()
        )));
    };
    let mut formatted: Vec<(String, MergeValue)> = Vec::new();
    for property in composite_type.properties {
        if !value.is_truthy() {
            continue;
        }
        let sub_value = value.optional_property(property.name);
        if matches!(sub_value, MergeValue::Undefined) {
            continue;
        }
        assign(
            &mut formatted,
            &format!("{}{}", field.name, capitalize(property.name)),
            format_field_metadata_value(sub_value, &property.field_type)?,
        );
    }
    Ok(formatted)
}

/// `formatData`: a falsy value as it is, an array item by item, an object with composite fields flattened to
/// `<field><Sub>` keys and RAW_JSON strings parsed; an unknown key raises `Field metadata for field "<key>" is
/// missing in object metadata <nameSingular>`.
pub fn format_data(
    data: &MergeValue,
    flat_object_metadata: &PortObjectMetadata,
    fields_by_id: &HashMap<String, PortFieldMetadata>,
) -> Result<MergeValue, DuplicateDetectionError> {
    let maps = build_field_maps_from_object_metadata(fields_by_id, flat_object_metadata);
    format_data_with_maps(data, flat_object_metadata, fields_by_id, &maps)
}

fn format_data_with_maps(
    data: &MergeValue,
    flat_object_metadata: &PortObjectMetadata,
    fields_by_id: &HashMap<String, PortFieldMetadata>,
    maps: &crate::port_metadata::FieldMapsForObject,
) -> Result<MergeValue, DuplicateDetectionError> {
    if !data.is_truthy() {
        return Ok(data.clone());
    }
    if let MergeValue::Array(items) = data {
        return items
            .iter()
            .map(|item| format_data_with_maps(item, flat_object_metadata, fields_by_id, maps))
            .collect::<Result<Vec<_>, _>>()
            .map(MergeValue::Array);
    }

    let mut new_data: Vec<(String, MergeValue)> = Vec::new();
    for (key, value) in own_entries(data)? {
        let field_metadata_id = lookup(&maps.field_id_by_name, &key)
            .or_else(|| lookup(&maps.field_id_by_join_column_name, &key));
        let field = match field_metadata_id {
            Some(MapEntry::Id(id)) => fields_by_id.get(id),
            Some(MapEntry::Prototype) => {
                return Err(DuplicateDetectionError::Error(MergeError {
                    class: "TypeError",
                    message: PROTOTYPE_ID_MESSAGE.to_string(),
                }))
            }
            None => None,
        };
        let Some(field) = field else {
            return Err(plain_error(format!(
                "Field metadata for field \"{key}\" is missing in object metadata {}",
                flat_object_metadata.name_singular
            )));
        };
        if field.field_type.is_composite() {
            for (flat_key, flat_value) in format_composite_field(&value, field)? {
                assign(&mut new_data, &flat_key, flat_value);
            }
        } else {
            assign(
                &mut new_data,
                &key,
                format_field_metadata_value(&value, &field.field_type)?,
            );
        }
    }
    Ok(build_object(new_data))
}

// ---- column names --------------------------------------------------------------------------------------------------

/// `getFieldMetadataIdToColumnNamesMap` with `processFieldMetadataForColumnNameMapping`: field id -> its column
/// names, in `fieldIds` order (a field id the maps cannot resolve raises ENTITY_NOT_FOUND, morph relation heads
/// and ONE_TO_MANY relations are skipped, composites list one column per property, a relation its join column).
pub fn get_field_metadata_id_to_column_names_map(
    flat_object_metadata: &PortObjectMetadata,
    fields_by_id: &HashMap<String, PortFieldMetadata>,
) -> Result<Vec<(String, Vec<String>)>, DuplicateDetectionError> {
    let mut map: Vec<(String, Vec<String>)> = Vec::new();
    for field_metadata_id in &flat_object_metadata.field_ids {
        let field = fields_by_id
            .get(field_metadata_id)
            .ok_or(DuplicateDetectionError::EntityNotFound)?;
        if field.is_morph_relation_head() {
            continue;
        }
        if field.field_type.is_composite() {
            let composite_type = composite_type_definition(&field.field_type)
                .ok_or_else(|| plain_error("Composite type not found".to_string()))?;
            for property in composite_type.properties {
                let column_name = format!("{}{}", field.name, pascal_case(property.name));
                // set(id, [...existingColumns, columnName])
                match map.iter_mut().find(|(id, _)| id == field_metadata_id) {
                    Some(slot) => slot.1.push(column_name),
                    None => map.push((field_metadata_id.clone(), vec![column_name])),
                }
            }
        } else if field.is_morph_or_relation() {
            if field.settings.relation_type == Some(RelationType::OneToMany) {
                continue;
            }
            assign(
                &mut map,
                field_metadata_id,
                vec![format!("{}Id", field.name)],
            );
        } else {
            assign(&mut map, field_metadata_id, vec![field.name.clone()]);
        }
    }
    Ok(map)
}

/// `getAllSelectableColumnNames`: every column name with whether it is readable (not a column of an unreadable
/// field).
pub fn get_all_selectable_column_names(
    unreadable_field_metadata_ids: &[String],
    flat_object_metadata: &PortObjectMetadata,
    fields_by_id: &HashMap<String, PortFieldMetadata>,
) -> Result<Vec<(String, bool)>, DuplicateDetectionError> {
    let map = get_field_metadata_id_to_column_names_map(flat_object_metadata, fields_by_id)?;
    let unreadable_column_names: Vec<&String> = unreadable_field_metadata_ids
        .iter()
        .filter_map(|id| {
            map.iter()
                .find(|(key, _)| key == id)
                .map(|(_, columns)| columns)
        })
        .flatten()
        .collect();
    let mut selectable: Vec<(String, bool)> = Vec::new();
    for (_, columns) in &map {
        for column in columns {
            assign(
                &mut selectable,
                column,
                !unreadable_column_names.contains(&column),
            );
        }
    }
    Ok(selectable)
}

/// `buildDuplicateSourceColumnsToSelect`: the readable columns that are `id` or occur in the duplicate criteria.
pub fn build_duplicate_source_columns_to_select(
    flat_object_metadata: &PortObjectMetadata,
    duplicate_criteria: Option<&[Vec<String>]>,
    fields_by_id: &HashMap<String, PortFieldMetadata>,
    unreadable_field_metadata_ids: &[String],
) -> Result<Vec<(String, bool)>, DuplicateDetectionError> {
    let duplicate_column_names: Vec<&str> = std::iter::once("id")
        .chain(
            duplicate_criteria
                .unwrap_or_default()
                .iter()
                .flatten()
                .map(String::as_str),
        )
        .collect();
    let selectable = get_all_selectable_column_names(
        unreadable_field_metadata_ids,
        flat_object_metadata,
        fields_by_id,
    )?;
    Ok(selectable
        .into_iter()
        .filter(|(column_name, can_read)| {
            *can_read && duplicate_column_names.contains(&column_name.as_str())
        })
        .collect())
}

// ---- buildDuplicateConditions --------------------------------------------------------------------------------------

/// `value && value.length >= min`: JS truthiness, then `value.length` (string: UTF-16 units; array; an own numeric
/// `length` member) compared as numbers; every other value has no usable length.
fn passes_min_length(value: &MergeValue, min_length: f64) -> bool {
    if !value.is_truthy() {
        return false;
    }
    let length = match value {
        MergeValue::String(text) => Some(text.encode_utf16().count() as f64),
        MergeValue::Array(items) => Some(items.len() as f64),
        MergeValue::Object(_) => match value.optional_property("length") {
            MergeValue::Number(number) => Some(*number),
            _ => None,
        },
        _ => None,
    };
    length.is_some_and(|length| length >= min_length)
}

/// `buildDuplicateConditions`: `{}` without records; else, for every record and every duplicate criterion whose
/// columns all hold a value of at least `min_length_of_string_for_duplicate_check` characters, one condition
/// (`{ field: { eq } }`, composite sub-fields as `{ parent: { sub: { eq } } }`); the filter is `{ or: conditions }`
/// plus `id: { neq }` when a record id to exclude is given (truthy), or `{}` when there is no condition.
pub fn build_duplicate_conditions(
    flat_object_metadata: &PortObjectMetadata,
    duplicate_criteria: Option<&[Vec<String>]>,
    fields_by_id: &HashMap<String, PortFieldMetadata>,
    records: Option<&MergeValue>,
    filtering_by_existing_record_id: Option<&MergeValue>,
    min_length_of_string_for_duplicate_check: f64,
) -> Result<MergeValue, DuplicateDetectionError> {
    let records = match records {
        Some(MergeValue::Array(items)) if !items.is_empty() => items,
        _ => return Ok(MergeValue::Object(Vec::new())),
    };
    let criteria_collection = duplicate_criteria.unwrap_or_default();

    let formatted_records = match format_data(
        &MergeValue::Array(records.clone()),
        flat_object_metadata,
        fields_by_id,
    )? {
        MergeValue::Array(items) => items,
        _ => Vec::new(),
    };
    let composite_field_metadata_map =
        get_composite_field_metadata_map(flat_object_metadata, fields_by_id);

    let mut conditions: Vec<MergeValue> = Vec::new();
    for record in &formatted_records {
        for criteria in criteria_collection {
            // criteria.every(columnName => value && value.length >= min)
            let mut all_match = true;
            for column_name in criteria {
                if !passes_min_length(
                    record.property(column_name)?,
                    min_length_of_string_for_duplicate_check,
                ) {
                    all_match = false;
                    break;
                }
            }
            if !all_match {
                continue;
            }
            let mut condition: Vec<(String, MergeValue)> = Vec::new();
            for column_name in criteria {
                let value = record.property(column_name)?.clone();
                let eq = MergeValue::Object(vec![("eq".to_string(), value)]);
                let composite = composite_field_metadata_map
                    .iter()
                    .find(|(column, _)| column == column_name)
                    .map(|(_, entry)| entry);
                match composite {
                    Some(entry) => {
                        // condition[parent] = { ...condition[parent], [name]: { eq } }
                        let mut inner: Vec<(String, MergeValue)> =
                            match condition.iter().find(|(key, _)| *key == entry.parent_field) {
                                Some((_, MergeValue::Object(existing))) => existing.clone(),
                                _ => Vec::new(),
                            };
                        assign(&mut inner, entry.property.name, eq);
                        assign(
                            &mut condition,
                            &entry.parent_field,
                            MergeValue::Object(inner),
                        );
                    }
                    None => assign(&mut condition, column_name, eq),
                }
            }
            conditions.push(MergeValue::Object(condition));
        }
    }

    let mut filter: Vec<(String, MergeValue)> = Vec::new();
    if !conditions.is_empty() {
        filter.push(("or".to_string(), MergeValue::Array(conditions)));
        if let Some(id) = filtering_by_existing_record_id {
            if id.is_truthy() {
                filter.push((
                    "id".to_string(),
                    MergeValue::Object(vec![("neq".to_string(), id.clone())]),
                ));
            }
        }
    }
    Ok(MergeValue::Object(filter))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::golden_fixtures::FlatSpec;
    use crate::port_metadata::PortFieldSettings;
    use serde_json::{json, Value};

    const MIN_LENGTH: f64 = 3.0;

    fn mv(value: Value) -> MergeValue {
        MergeValue::from(&value)
    }

    fn field(id: &str, name: &str, field_type: FieldType) -> PortFieldMetadata {
        PortFieldMetadata {
            id: id.to_string(),
            universal_identifier: id.to_string(),
            name: name.to_string(),
            object_metadata_id: "object-id".to_string(),
            field_type,
            is_nullable: true,
            relation_target_object_metadata_id: None,
            morph_id: None,
            settings: PortFieldSettings::default(),
        }
    }

    fn setup(
        fields: Vec<PortFieldMetadata>,
    ) -> (PortObjectMetadata, HashMap<String, PortFieldMetadata>) {
        let object = PortObjectMetadata {
            id: "object-id".to_string(),
            name_singular: "person".to_string(),
            field_ids: fields.iter().map(|f| f.id.clone()).collect(),
        };
        (
            object,
            fields.into_iter().map(|f| (f.id.clone(), f)).collect(),
        )
    }

    fn criteria(value: Value) -> Vec<Vec<String>> {
        value
            .as_array()
            .unwrap()
            .iter()
            .map(|group| {
                group
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|c| c.as_str().unwrap().to_string())
                    .collect()
            })
            .collect()
    }

    // ---- build-duplicate-conditions.utils.spec.ts: 4 `it` / 4 `expect` --------------------------------------------

    fn person() -> (PortObjectMetadata, HashMap<String, PortFieldMetadata>) {
        setup(vec![
            field("name-id", "name", FieldType::FullName),
            field("emails-id", "emails", FieldType::Emails),
            field("linkedinLink-id", "linkedinLink", FieldType::Links),
            field("jobTitle-id", "jobTitle", FieldType::Text),
        ])
    }

    fn person_records() -> MergeValue {
        mv(json!([{
            "name": {"firstName": "Testfirst", "lastName": "Testlast"},
            "emails": {"primaryEmail": "test@test.fr", "additionalEmails": []},
            "linkedinLink": {"primaryLinkLabel": "", "primaryLinkUrl": "", "secondaryLinks": []},
            "jobTitle": "Test job"
        }]))
    }

    fn conditions(criteria_json: Value, filtering: Option<&str>) -> Value {
        let (object, fields) = person();
        let filtering = filtering.map(|id| MergeValue::String(id.to_string()));
        let duplicate = criteria(criteria_json);
        build_duplicate_conditions(
            &object,
            Some(duplicate.as_slice()),
            &fields,
            Some(&person_records()),
            filtering.as_ref(),
            MIN_LENGTH,
        )
        .unwrap()
        .to_tagged()
    }

    #[test]
    fn should_build_conditions_based_on_duplicate_criteria_from_composite_field() {
        assert_eq!(
            conditions(json!([["emailsPrimaryEmail"]]), Some("recordId")),
            json!({
                "or": [{"emails": {"primaryEmail": {"eq": "test@test.fr"}}}],
                "id": {"neq": "recordId"}
            })
        );
    }

    #[test]
    fn should_build_conditions_based_on_duplicate_criteria_from_basic_field() {
        assert_eq!(
            conditions(json!([["jobTitle"]]), Some("recordId")),
            json!({"or": [{"jobTitle": {"eq": "Test job"}}], "id": {"neq": "recordId"}})
        );
    }

    #[test]
    fn should_not_build_conditions_based_on_duplicate_criteria_if_record_value_is_null_or_too_small(
    ) {
        assert_eq!(
            conditions(json!([["linkedinLinkPrimaryLinkUrl"]]), Some("recordId")),
            json!({})
        );
    }

    #[test]
    fn should_build_conditions_based_on_duplicate_criteria_and_without_record_id_filter() {
        assert_eq!(
            conditions(json!([["jobTitle"]]), None),
            json!({"or": [{"jobTitle": {"eq": "Test job"}}]})
        );
    }

    // ---- build-duplicate-source-columns-to-select.util.spec.ts: 3 `it` / 3 `expect` -------------------------------

    fn source_fields() -> (PortObjectMetadata, HashMap<String, PortFieldMetadata>) {
        setup(vec![
            field("id-id", "id", FieldType::Uuid),
            field("name-id", "name", FieldType::FullName),
            field("emails-id", "emails", FieldType::Emails),
            field("jobTitle-id", "jobTitle", FieldType::Text),
        ])
    }

    fn selected(result: Vec<(String, bool)>) -> Vec<(String, bool)> {
        result
    }

    #[test]
    fn loads_only_id_and_matching_columns_including_composite_criteria() {
        let (object, fields) = source_fields();
        let duplicate = criteria(json!([
            ["nameFirstName", "nameLastName"],
            ["emailsPrimaryEmail"]
        ]));
        let result = build_duplicate_source_columns_to_select(
            &object,
            Some(duplicate.as_slice()),
            &fields,
            &[],
        )
        .unwrap();
        assert_eq!(
            selected(result),
            vec![
                ("id".to_string(), true),
                ("nameFirstName".to_string(), true),
                ("nameLastName".to_string(), true),
                ("emailsPrimaryEmail".to_string(), true),
            ]
        );
    }

    #[test]
    fn does_not_load_unreadable_matching_fields() {
        let (object, fields) = source_fields();
        let duplicate = criteria(json!([
            ["nameFirstName", "nameLastName"],
            ["emailsPrimaryEmail"]
        ]));
        let result = build_duplicate_source_columns_to_select(
            &object,
            Some(duplicate.as_slice()),
            &fields,
            &["name-id".to_string()],
        )
        .unwrap();
        assert_eq!(
            result,
            vec![
                ("id".to_string(), true),
                ("emailsPrimaryEmail".to_string(), true)
            ]
        );
    }

    #[test]
    fn loads_only_id_when_no_duplicate_criteria_exist() {
        let (object, fields) = source_fields();
        let result = build_duplicate_source_columns_to_select(&object, None, &fields, &[]).unwrap();
        assert_eq!(result, vec![("id".to_string(), true)]);
    }

    // ---- get-field-metadata-id-to-column-names-map.util.spec.ts: 5 `it` / 16 `expect` ----------------------------

    fn column_map(fields: Vec<PortFieldMetadata>) -> Vec<(String, Vec<String>)> {
        let (object, by_id) = setup(fields);
        get_field_metadata_id_to_column_names_map(&object, &by_id).unwrap()
    }

    fn get<'a>(map: &'a [(String, Vec<String>)], id: &str) -> &'a [String] {
        map.iter()
            .find(|(key, _)| key == id)
            .map(|(_, columns)| columns.as_slice())
            .unwrap_or_default()
    }

    #[test]
    fn should_return_a_map_with_single_column_name_for_simple_field_types() {
        let result = column_map(vec![
            field("field-1", "name", FieldType::Text),
            field("field-2", "age", FieldType::Number),
        ]);
        assert_eq!(get(&result, "field-1"), ["name"]);
        assert_eq!(get(&result, "field-2"), ["age"]);
        assert_eq!(result.len(), 2);
    }

    #[test]
    fn should_return_multiple_column_names_for_full_name_composite_type() {
        let result = column_map(vec![field("field-1", "fullName", FieldType::FullName)]);
        assert_eq!(
            get(&result, "field-1"),
            ["fullNameFirstName", "fullNameLastName"]
        );
        assert_eq!(result.len(), 1);
    }

    #[test]
    fn should_return_multiple_column_names_for_currency_composite_type() {
        let result = column_map(vec![field("field-1", "price", FieldType::Currency)]);
        assert_eq!(
            get(&result, "field-1"),
            ["priceAmountMicros", "priceCurrencyCode"]
        );
        assert_eq!(result.len(), 1);
    }

    #[test]
    fn should_handle_multiple_composite_fields() {
        let result = column_map(vec![
            field("field-1", "fullName", FieldType::FullName),
            field("field-2", "price", FieldType::Currency),
            field("field-3", "name", FieldType::Text),
        ]);
        assert_eq!(
            get(&result, "field-1"),
            ["fullNameFirstName", "fullNameLastName"]
        );
        assert_eq!(
            get(&result, "field-2"),
            ["priceAmountMicros", "priceCurrencyCode"]
        );
        assert_eq!(get(&result, "field-3"), ["name"]);
        assert_eq!(result.len(), 3);
    }

    #[test]
    fn should_handle_both_simple_and_composite_field_types() {
        let result = column_map(vec![
            field("field-1", "name", FieldType::Text),
            field("field-2", "fullName", FieldType::FullName),
            field("field-3", "age", FieldType::Number),
            field("field-4", "price", FieldType::Currency),
        ]);
        assert_eq!(get(&result, "field-1"), ["name"]);
        assert_eq!(
            get(&result, "field-2"),
            ["fullNameFirstName", "fullNameLastName"]
        );
        assert_eq!(get(&result, "field-3"), ["age"]);
        assert_eq!(
            get(&result, "field-4"),
            ["priceAmountMicros", "priceCurrencyCode"]
        );
        assert_eq!(result.len(), 4);
    }

    // ---- own -------------------------------------------------------------------------------------------------------

    #[test]
    fn format_data_flattens_composites_parses_raw_json_and_names_unknown_keys() {
        let (object, fields) = setup(vec![
            field("n", "name", FieldType::FullName),
            field("m", "meta", FieldType::RawJson),
        ]);
        let data = mv(json!({"name": {"firstName": "a"}, "meta": "{\"k\":1}"}));
        let formatted = format_data(&data, &object, &fields).unwrap();
        assert!(crate::golden::tagged_eq(
            &formatted.to_tagged(),
            &json!({"nameFirstName": "a", "meta": {"k": 1}})
        ));
        let error = format_data(&mv(json!({"nope": 1})), &object, &fields).unwrap_err();
        assert_eq!(
            error.message(),
            "Field metadata for field \"nope\" is missing in object metadata person"
        );
        let error = format_data(&mv(json!({"meta": "not json"})), &object, &fields).unwrap_err();
        assert_eq!(error.message(), "SyntaxError: JSON.parse");
        assert_eq!(
            format_data(&MergeValue::Null, &object, &fields).unwrap(),
            MergeValue::Null
        );
    }

    #[test]
    fn a_field_id_the_maps_cannot_resolve_raises_entity_not_found() {
        let (mut object, fields) = setup(vec![field("a", "a", FieldType::Text)]);
        object.field_ids.push("ghost".to_string());
        let error = get_field_metadata_id_to_column_names_map(&object, &fields).unwrap_err();
        assert_eq!(error.code(), Some("ENTITY_NOT_FOUND"));
        assert_eq!(error.message(), "Could not find flat entity in maps");
    }

    #[test]
    fn short_inputs_do_not_panic() {
        let (object, fields) = setup(vec![]);
        assert!(get_composite_field_metadata_map(&object, &fields).is_empty());
        assert!(get_all_selectable_column_names(&[], &object, &fields)
            .unwrap()
            .is_empty());
        let filter =
            build_duplicate_conditions(&object, None, &fields, None, None, MIN_LENGTH).unwrap();
        assert_eq!(filter, MergeValue::Object(vec![]));
        let filter = build_duplicate_conditions(
            &object,
            None,
            &fields,
            Some(&MergeValue::Array(vec![])),
            None,
            MIN_LENGTH,
        )
        .unwrap();
        assert_eq!(filter, MergeValue::Object(vec![]));
    }

    /// The golden test: every row of duplicate-detection.json.
    #[test]
    fn golden_duplicate_detection() {
        use crate::golden::{self, Outcome};

        let golden = golden::load(include_str!(
            "../../../contract/js-golden/duplicate-detection.json"
        ));
        let stats = golden::replay("duplicate-detection", &golden, |row| {
            let input = &row.input;
            let spec = FlatSpec::of(input);
            let unreadable: Vec<String> = input["unreadableFieldMetadataIds"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|id| id.as_str().unwrap_or_default().to_string())
                .collect();
            let pairs = |entries: Vec<(String, bool)>| -> Value {
                Value::Array(entries.into_iter().map(|(k, v)| json!([k, v])).collect())
            };
            let output: Result<Value, DuplicateDetectionError> = match row
                .function
                .as_deref()
                .unwrap_or_default()
            {
                "buildDuplicateConditions" => {
                    let records = input.get("records").map(MergeValue::from_tagged);
                    let id = input
                        .get("filteringByExistingRecordId")
                        .map(MergeValue::from_tagged);
                    build_duplicate_conditions(
                        &spec.object,
                        spec.duplicate_criteria.as_deref(),
                        &spec.fields_by_id,
                        records.as_ref(),
                        id.as_ref(),
                        MIN_LENGTH,
                    )
                    .map(|filter| filter.to_tagged())
                }
                "formatData" => format_data(
                    &MergeValue::from_tagged(&input["data"]),
                    &spec.object,
                    &spec.fields_by_id,
                )
                .map(|data| data.to_tagged()),
                "getCompositeFieldMetadataMap" => Ok(Value::Array(
                    get_composite_field_metadata_map(&spec.object, &spec.fields_by_id)
                        .into_iter()
                        .map(|(column, entry)| {
                            let mut object = serde_json::Map::new();
                            object.insert("parentField".into(), json!(entry.parent_field));
                            object.insert("name".into(), json!(entry.property.name));
                            object.insert(
                                "type".into(),
                                json!(entry.property.field_type.as_upstream()),
                            );
                            json!([column, Value::Object(object)])
                        })
                        .collect(),
                )),
                "getFieldMetadataIdToColumnNamesMap" => {
                    get_field_metadata_id_to_column_names_map(&spec.object, &spec.fields_by_id).map(
                        |map| {
                            Value::Array(
                                map.into_iter()
                                    .map(|(id, columns)| json!([id, columns]))
                                    .collect(),
                            )
                        },
                    )
                }
                "getAllSelectableColumnNames" => {
                    get_all_selectable_column_names(&unreadable, &spec.object, &spec.fields_by_id)
                        .map(pairs)
                }
                "buildDuplicateSourceColumnsToSelect" => build_duplicate_source_columns_to_select(
                    &spec.object,
                    spec.duplicate_criteria.as_deref(),
                    &spec.fields_by_id,
                    &unreadable,
                )
                .map(pairs),
                other => return Outcome::Unsupported(format!("function {other:?}")),
            };
            match output {
                Ok(value) => Outcome::Output(value),
                Err(error) => Outcome::Throws {
                    message: error.message().to_string(),
                    code: error.code().map(String::from),
                    user_friendly_message: error.user_friendly_message().map(String::from),
                },
            }
        });
        // one optional row: JSON.parse keeps the sign of -0, the crate's JSON value cannot (declared)
        assert_eq!(stats.replayed, 361);
        assert_eq!(stats.optional_replayed + stats.optional_skipped, 1);
        assert_eq!(stats.optional_mismatched, 1);
        assert_eq!(stats.not_expressible, 0);
    }
}
