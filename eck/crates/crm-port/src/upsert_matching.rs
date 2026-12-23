//! Q-032 `upsert_matching`: the decision part of `createMany ... upsert: true`.
//!
//! Ports, under `packages/twenty-server/src/engine/api/common/common-query-runners/common-create-many-query-runner/`:
//! `utils/get-value-from-path.util.ts` -> [`get_value_from_path`], `utils/get-matching-record-id.util.ts` ->
//! [`get_matching_record_id`], `utils/categorize-records.util.ts` -> [`categorize_records`],
//! `utils/build-where-conditions.util.ts` -> [`build_where_conditions`], `utils/get-conflicting-fields.util.ts` ->
//! [`get_conflicting_fields`], `types/conflicting-field-group.type.ts` -> [`ConflictingFieldGroup`],
//! [`ConflictingProperty`].
//!
//! # Values and metadata
//!
//! Records are [`MergeValue`]s (Q-030: JSON plus `undefined`, `NaN`, `-0`, ...). Metadata is the crate's narrow
//! view: [`PortFieldMetadata`] / [`PortObjectMetadata`] and the index view [`PortIndexMetadata`] added to
//! `port_metadata` by this item; upstream's `FlatEntityMaps` double lookup (id -> universal identifier -> entity,
//! a miss at either step is `undefined`) is a `HashMap<id, _>` the caller builds, leaving out an entity that the
//! maps cannot resolve. `indexMetadataIds` of the flat object is the separate parameter `index_metadata_ids`.
//!
//! # TypeORM
//!
//! The `FindOperator`s `In`, `Equal` and `IsNull` are [`FindOperator`]; a `WhereCondition` is an ordered list of
//! `(column, operator)` pairs (JS own-key order matters: `{ ...condition, ...{ deletedAt: IsNull() } }` puts the
//! column first, the composite form starts with `deletedAt`). An existing key is overwritten in place.
//!
//! # JS semantics reproduced (golden rows of `upsert-matching.json`)
//!
//! `isDefined` is neither `undefined` nor `null` (so `''`, `0`, `false` and `NaN` are values); `===` is strict
//! equality (`NaN` never equals, objects are references: never equal); `new Set` is SameValueZero and turns `-0`
//! into `+0`; `` `${value}` `` is JS `ToString` ([`template_string`]); the composite de-duplication key is
//! `JSON.stringify` of the entries sorted by column ([`json_stringify`]: `NaN` and `Infinity` are `null`, so two
//! tuples that differ only there collapse); `[...fields].sort((a, b) => a.order - b.order)` is stable.
//!
//! `localeCompare` (the sort of the composite key) is replaced by code-unit order: the key is only compared with
//! other keys built by the same sort, so any total order gives the same de-duplication - the rows use mixed-case,
//! accented and swapped column orders across groups and agree.
//!
//! Not covered: a path that names an `Object.prototype` member (`constructor`, `toString`: JS finds the inherited
//! function, which is `isDefined`), a path whose parent is a string or an array read with `length` or an index, an
//! integer-like column name (JS orders such keys first in the condition object), a `Date` or a function as a
//! record value in the conflict message, records that are not objects.

use crate::composite_type_definitions::composite_type_definition;
use crate::js::js_number_to_string;
use crate::merge_field_values::{same_value_zero, strict_equals, unique_set, MergeValue};
use crate::port_errors::{CommonQueryRunnerException, CommonQueryRunnerExceptionCode};
use crate::port_metadata::{
    PortFieldMetadata, PortIndexMetadata, PortObjectMetadata, RelationType,
};
use crate::record_update_merge::{build_object, spread_entries};
use crate::shared_basics::pascal_case;
use crm_core::metadata::FieldType;
use std::collections::HashMap;

/// `ConflictingProperty`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConflictingProperty {
    pub full_path: String,
    pub column: String,
    pub field_type: FieldType,
}

/// `ConflictingFieldGroup`. `is_ignoring_deleted_records` is `isIgnoringDeletedRecords` (absent / `false` / `true`;
/// only the truthiness is ever read).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConflictingFieldGroup {
    pub base_fields: Vec<String>,
    pub conflicting_properties: Vec<ConflictingProperty>,
    pub is_ignoring_deleted_records: bool,
}

/// `getValueFromPath`: `record[path]` for a path without a dot, else `record[parent]?.[child]` of the FIRST two
/// parts (a third part is ignored). `undefined` is [`MergeValue::Undefined`].
pub fn get_value_from_path(record: &MergeValue, path: &str) -> MergeValue {
    let mut parts = path.split('.');
    let first = parts.next().unwrap_or_default();
    let Some(child) = parts.next() else {
        return record.optional_property(path).clone();
    };
    let parent = record.optional_property(first);
    if !parent.is_defined() {
        return MergeValue::Undefined;
    }
    parent.optional_property(child).clone()
}

/// `` `${value}` ``: JS `ToString` of a value (an array joins its items with `,`, null / undefined items empty).
fn template_string(value: &MergeValue) -> String {
    match value {
        MergeValue::Undefined => "undefined".to_string(),
        MergeValue::Null => "null".to_string(),
        MergeValue::Bool(boolean) => boolean.to_string(),
        MergeValue::Number(number) => js_number_to_string(*number),
        MergeValue::String(text) => text.clone(),
        MergeValue::Array(items) => items
            .iter()
            .map(|item| match item {
                MergeValue::Null | MergeValue::Undefined => String::new(),
                other => template_string(other),
            })
            .collect::<Vec<_>>()
            .join(","),
        MergeValue::Object(_) => "[object Object]".to_string(),
        // not covered (see the module doc): the text JS prints for a Date or a function is not reproduced
        MergeValue::Date(None) => "Invalid Date".to_string(),
        MergeValue::Date(Some(iso)) => iso.clone(),
        MergeValue::Function => "function".to_string(),
    }
}

/// `getMatchingRecordId`: the id of the one existing record that matches a group, `undefined` when none does;
/// several different ids raise `UPSERT_MULTIPLE_MATCHING_RECORDS_CONFLICT`.
pub fn get_matching_record_id(
    record: &MergeValue,
    conflicting_field_groups: &[ConflictingFieldGroup],
    existing_records: &[MergeValue],
) -> Result<MergeValue, CommonQueryRunnerException> {
    let mut matching_record_ids: Vec<MergeValue> = Vec::new();
    for field_group in conflicting_field_groups {
        let request_field_values: Vec<(&ConflictingProperty, MergeValue)> = field_group
            .conflicting_properties
            .iter()
            .map(|property| (property, get_value_from_path(record, &property.full_path)))
            .collect();
        if request_field_values
            .iter()
            .any(|(_, value)| !value.is_defined())
        {
            continue;
        }
        let candidate_records: Vec<&MergeValue> = existing_records
            .iter()
            .filter(|existing| {
                !field_group.is_ignoring_deleted_records
                    || !existing.optional_property("deletedAt").is_defined()
            })
            .collect();
        let matching_record = candidate_records.iter().find(|existing_record| {
            request_field_values.iter().all(|(property, value)| {
                let existing_value = get_value_from_path(existing_record, &property.full_path);
                existing_value.is_defined() && strict_equals(&existing_value, value)
            })
        });
        if let Some(matching) = matching_record {
            matching_record_ids.push(matching.optional_property("id").clone());
        }
    }

    // [...new Set(ids)].length > 1
    let mut distinct: Vec<&MergeValue> = Vec::new();
    for id in &matching_record_ids {
        if !distinct.iter().any(|seen| same_value_zero(seen, id)) {
            distinct.push(id);
        }
    }
    if distinct.len() > 1 {
        let conflicting_fields_values = conflicting_field_groups
            .iter()
            .filter_map(|group| {
                let values: Vec<String> = group
                    .conflicting_properties
                    .iter()
                    .filter_map(|property| {
                        let value = get_value_from_path(record, &property.full_path);
                        value
                            .is_defined()
                            .then(|| format!("{}: {}", property.full_path, template_string(&value)))
                    })
                    .collect();
                if values.is_empty() {
                    return None;
                }
                Some(format!(
                    "{} ({})",
                    group.base_fields.join(", "),
                    values.join(", ")
                ))
            })
            .collect::<Vec<_>>()
            .join("; ");
        let message = format!(
            "Multiple records found with the same unique field values for {conflicting_fields_values}. Cannot determine which record to update."
        );
        return Err(CommonQueryRunnerException::new(
            message.clone(),
            CommonQueryRunnerExceptionCode::UpsertMultipleMatchingRecordsConflict,
            message,
        ));
    }

    Ok(matching_record_ids
        .into_iter()
        .next()
        .unwrap_or(MergeValue::Undefined))
}

/// `categorizeRecords`: `(recordsToUpdate, recordsToInsert)`; a record that matches an existing one becomes
/// `{ ...record, id: matchingRecordId }`.
pub fn categorize_records(
    records: &[MergeValue],
    conflicting_field_groups: &[ConflictingFieldGroup],
    existing_records: &[MergeValue],
) -> Result<(Vec<MergeValue>, Vec<MergeValue>), CommonQueryRunnerException> {
    let mut records_to_update = Vec::new();
    let mut records_to_insert = Vec::new();
    for record in records {
        let matching_record_id =
            get_matching_record_id(record, conflicting_field_groups, existing_records)?;
        if matching_record_id.is_defined() {
            let mut assignments = spread_entries(record);
            assignments.push(("id".to_string(), matching_record_id));
            records_to_update.push(build_object(assignments));
        } else {
            records_to_insert.push(record.clone());
        }
    }
    Ok((records_to_update, records_to_insert))
}

/// The TypeORM `FindOperator`s the conditions use.
#[derive(Debug, Clone, PartialEq)]
pub enum FindOperator {
    /// `In(values)`.
    In(Vec<MergeValue>),
    /// `Equal(value)`.
    Equal(MergeValue),
    /// `IsNull()`.
    IsNull,
}

/// A `WhereCondition`: `(column, operator)` in JS own-key order.
pub type WhereCondition = Vec<(String, FindOperator)>;

/// `condition[column] = operator`: overwrite in place, or append.
fn assign(condition: &mut WhereCondition, column: &str, operator: FindOperator) {
    match condition
        .iter_mut()
        .find(|(existing, _)| existing == column)
    {
        Some(slot) => slot.1 = operator,
        None => condition.push((column.to_string(), operator)),
    }
}

/// `JSON.stringify` of a value that is not `undefined` / a function at the top level (those are `None`); inside an
/// array they are `null`, inside an object the member is dropped; `NaN` and the infinities are `null`.
pub(crate) fn json_stringify(value: &MergeValue) -> Option<String> {
    Some(match value {
        MergeValue::Undefined | MergeValue::Function => return None,
        MergeValue::Null => "null".to_string(),
        MergeValue::Bool(boolean) => boolean.to_string(),
        MergeValue::Number(number) => {
            if number.is_finite() {
                js_number_to_string(*number)
            } else {
                "null".to_string()
            }
        }
        MergeValue::String(text) => serde_json::to_string(text).unwrap_or_default(),
        MergeValue::Array(items) => format!(
            "[{}]",
            items
                .iter()
                .map(|item| json_stringify(item).unwrap_or_else(|| "null".to_string()))
                .collect::<Vec<_>>()
                .join(",")
        ),
        MergeValue::Object(entries) => format!(
            "{{{}}}",
            entries
                .iter()
                .filter_map(|(key, item)| {
                    json_stringify(item).map(|text| {
                        format!(
                            "{}:{}",
                            serde_json::to_string(key).unwrap_or_default(),
                            text
                        )
                    })
                })
                .collect::<Vec<_>>()
                .join(",")
        ),
        MergeValue::Date(None) => "null".to_string(),
        MergeValue::Date(Some(iso)) => serde_json::to_string(iso).unwrap_or_default(),
    })
}

/// `buildCompositeConditionKey`: `JSON.stringify` of the `[column, value]` entries sorted by column.
fn build_composite_condition_key(condition_entries: &[(String, MergeValue)]) -> String {
    let mut sorted: Vec<&(String, MergeValue)> = condition_entries.iter().collect();
    sorted.sort_by(|a, b| a.0.encode_utf16().cmp(b.0.encode_utf16()));
    format!(
        "[{}]",
        sorted
            .iter()
            .map(|(column, value)| format!(
                "[{},{}]",
                serde_json::to_string(column).unwrap_or_default(),
                json_stringify(value).unwrap_or_else(|| "null".to_string())
            ))
            .collect::<Vec<_>>()
            .join(",")
    )
}

/// `buildWhereConditions`: per group one `IN` condition (single column, the distinct defined values) or one
/// `Equal` condition per distinct tuple (several columns, a record missing a part is skipped, one shared set of
/// keys across groups); `deletedAt IS NULL` is added for a group that ignores deleted records.
pub fn build_where_conditions(
    records: &[MergeValue],
    conflicting_field_groups: &[ConflictingFieldGroup],
) -> Vec<WhereCondition> {
    let mut where_conditions: Vec<WhereCondition> = Vec::new();
    let mut seen_composite_condition_keys: Vec<String> = Vec::new();

    for group in conflicting_field_groups {
        let properties = &group.conflicting_properties;
        let live_records_condition = |condition: &mut WhereCondition| {
            if group.is_ignoring_deleted_records {
                assign(condition, "deletedAt", FindOperator::IsNull);
            }
        };

        if properties.len() == 1 {
            // buildSingleColumnCondition: [...new Set(values.filter(isDefined))]
            let distinct_values = unique_set(
                records
                    .iter()
                    .map(|record| get_value_from_path(record, &properties[0].full_path))
                    .filter(MergeValue::is_defined)
                    .collect(),
            );
            if !distinct_values.is_empty() {
                let mut condition: WhereCondition = Vec::new();
                assign(
                    &mut condition,
                    &properties[0].column,
                    FindOperator::In(distinct_values),
                );
                live_records_condition(&mut condition);
                where_conditions.push(condition);
            }
            continue;
        }

        for record in records {
            // buildCompositeConditionEntries
            let mut condition_entries: Vec<(String, MergeValue)> = Vec::new();
            let mut complete = true;
            for property in properties {
                let value = get_value_from_path(record, &property.full_path);
                if !value.is_defined() {
                    complete = false;
                    break;
                }
                condition_entries.push((property.column.clone(), value));
            }
            if !complete {
                continue;
            }
            let condition_key = build_composite_condition_key(&condition_entries);
            if seen_composite_condition_keys.contains(&condition_key) {
                continue;
            }
            seen_composite_condition_keys.push(condition_key);

            let mut condition: WhereCondition = Vec::new();
            live_records_condition(&mut condition);
            for (column, value) in condition_entries {
                assign(&mut condition, &column, FindOperator::Equal(value));
            }
            where_conditions.push(condition);
        }
    }

    where_conditions
}

/// `computeConflictingPropertiesForIndexField`.
fn compute_conflicting_properties_for_index_field(
    field: &PortFieldMetadata,
    sub_field_name: Option<&str>,
) -> Option<Vec<ConflictingProperty>> {
    if field.is_morph_or_relation() {
        if field.settings.relation_type != Some(RelationType::ManyToOne) {
            return None;
        }
        let join_column = format!("{}Id", field.name);
        return Some(vec![ConflictingProperty {
            full_path: join_column.clone(),
            column: join_column,
            field_type: field.field_type.clone(),
        }]);
    }

    if field.field_type.is_composite() {
        let composite_type = composite_type_definition(&field.field_type)?;
        let property_of = |property_name: &str| ConflictingProperty {
            full_path: format!("{}.{}", field.name, property_name),
            column: format!("{}{}", field.name, pascal_case(property_name)),
            field_type: field.field_type.clone(),
        };
        if let Some(sub_field_name) = sub_field_name {
            let property = composite_type
                .properties
                .iter()
                .find(|property| property.name == sub_field_name)?;
            return Some(vec![property_of(property.name)]);
        }
        return Some(
            composite_type
                .properties
                .iter()
                .filter(|property| property.is_included_in_unique_constraint)
                .map(|property| property_of(property.name))
                .collect(),
        );
    }

    Some(vec![ConflictingProperty {
        full_path: field.name.clone(),
        column: field.name.clone(),
        field_type: field.field_type.clone(),
    }])
}

/// `computeConflictingPropertiesForIndex`: `(baseFields, conflictingProperties)` of one unique index, `None` when
/// a field of the index is unknown or contributes nothing.
fn compute_conflicting_properties_for_index(
    index: &PortIndexMetadata,
    fields_by_id: &HashMap<String, PortFieldMetadata>,
) -> Option<(Vec<String>, Vec<ConflictingProperty>)> {
    let mut ordered: Vec<_> = index.flat_index_field_metadatas.iter().collect();
    // [...fields].sort((a, b) => a.order - b.order): stable; an unordered (NaN) difference counts as 0
    ordered.sort_by(|a, b| {
        a.order
            .partial_cmp(&b.order)
            .unwrap_or(std::cmp::Ordering::Equal)
    });

    let mut base_fields: Vec<String> = Vec::new();
    let mut conflicting_properties: Vec<ConflictingProperty> = Vec::new();
    for index_field in ordered {
        let field = fields_by_id.get(&index_field.field_metadata_id)?;
        let properties_for_field = compute_conflicting_properties_for_index_field(
            field,
            index_field.sub_field_name.as_deref(),
        )?;
        if properties_for_field.is_empty() {
            return None;
        }
        if !base_fields.contains(&field.name) {
            base_fields.push(field.name.clone());
        }
        conflicting_properties.extend(properties_for_field);
    }
    Some((base_fields, conflicting_properties))
}

/// `getConflictingFields`: the `id` group (when the object has an `id` field), then one group per unique index
/// (in `indexMetadataIds` order, a repeated id repeats the group); `isIgnoringDeletedRecords` for a one-field
/// index with the where clause `"deletedAt" IS NULL`.
pub fn get_conflicting_fields(
    flat_object_metadata: &PortObjectMetadata,
    index_metadata_ids: &[String],
    fields_by_id: &HashMap<String, PortFieldMetadata>,
    indexes_by_id: &HashMap<String, PortIndexMetadata>,
) -> Vec<ConflictingFieldGroup> {
    let mut conflicting_field_groups: Vec<ConflictingFieldGroup> = Vec::new();

    // getFlatFieldsFromFlatObjectMetadata(...).find(field => field.name === 'id'): fieldIds order, the ids the maps
    // cannot resolve dropped, morph relation heads filtered out
    let id_field = flat_object_metadata
        .field_ids
        .iter()
        .filter_map(|id| fields_by_id.get(id))
        .filter(|field| !field.is_morph_relation_head())
        .find(|field| field.name == "id");
    if let Some(id_field) = id_field {
        conflicting_field_groups.push(ConflictingFieldGroup {
            base_fields: vec!["id".to_string()],
            conflicting_properties: vec![ConflictingProperty {
                full_path: "id".to_string(),
                column: "id".to_string(),
                field_type: id_field.field_type.clone(),
            }],
            is_ignoring_deleted_records: false,
        });
    }

    let unique_indexes = index_metadata_ids
        .iter()
        .filter_map(|id| indexes_by_id.get(id))
        .filter(|index| index.is_unique);
    for index in unique_indexes {
        let Some((base_fields, conflicting_properties)) =
            compute_conflicting_properties_for_index(index, fields_by_id)
        else {
            continue;
        };
        if conflicting_properties.is_empty() {
            continue;
        }
        let is_unique_field_index_ignoring_deleted_records = index.flat_index_field_metadatas.len()
            == 1
            && index.index_where_clause.as_deref() == Some("\"deletedAt\" IS NULL");
        conflicting_field_groups.push(ConflictingFieldGroup {
            base_fields,
            conflicting_properties,
            is_ignoring_deleted_records: is_unique_field_index_ignoring_deleted_records,
        });
    }

    conflicting_field_groups
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::golden::tagged_eq;
    use crate::port_metadata::PortFieldSettings;
    use serde_json::{json, Value};

    fn mv(value: Value) -> MergeValue {
        MergeValue::from(&value)
    }

    fn list(value: Value) -> Vec<MergeValue> {
        match mv(value) {
            MergeValue::Array(items) => items,
            other => panic!("not an array: {other:?}"),
        }
    }

    fn property(full_path: &str, column: &str) -> ConflictingProperty {
        ConflictingProperty {
            full_path: full_path.to_string(),
            column: column.to_string(),
            field_type: match column {
                "id" => FieldType::Uuid,
                "companyId" => FieldType::Relation,
                _ if column.starts_with("emails") => FieldType::Emails,
                _ if column.starts_with("phones") => FieldType::Phones,
                _ => FieldType::Text,
            },
        }
    }

    fn group(base_fields: &[&str], properties: Vec<ConflictingProperty>) -> ConflictingFieldGroup {
        ConflictingFieldGroup {
            base_fields: base_fields.iter().map(|name| name.to_string()).collect(),
            conflicting_properties: properties,
            is_ignoring_deleted_records: false,
        }
    }

    fn ignoring(mut group: ConflictingFieldGroup) -> ConflictingFieldGroup {
        group.is_ignoring_deleted_records = true;
        group
    }

    fn text(value: &MergeValue) -> Option<&str> {
        match value {
            MergeValue::String(text) => Some(text),
            _ => None,
        }
    }

    // ---- get-value-from-path.util.spec.ts: 4 `it` / 4 `expect` ----------------------------------------------------

    fn base_record() -> MergeValue {
        mv(json!({
            "id": "recordId",
            "name": "John Doe",
            "parent": {"child": "nested-value", "empty": ""},
            "emailsField": {"primaryEmail": "john@example.com"}
        }))
    }

    #[test]
    fn returns_direct_field_value_for_single_level_path() {
        assert_eq!(
            get_value_from_path(&base_record(), "name"),
            MergeValue::String("John Doe".into())
        );
    }

    #[test]
    fn returns_nested_value_for_two_level_path() {
        assert_eq!(
            get_value_from_path(&base_record(), "parent.child"),
            MergeValue::String("nested-value".into())
        );
    }

    #[test]
    fn returns_undefined_when_parent_field_does_not_exist() {
        assert_eq!(
            get_value_from_path(&base_record(), "missing.child"),
            MergeValue::Undefined
        );
    }

    #[test]
    fn returns_undefined_when_child_field_does_not_exist_on_existing_parent() {
        assert_eq!(
            get_value_from_path(&base_record(), "parent.missing"),
            MergeValue::Undefined
        );
    }

    // ---- get-matching-record-id.util.spec.ts: 8 `it` / 10 `expect` -----------------------------------------------

    fn existing_records() -> Vec<MergeValue> {
        list(json!([
            {
                "id": "recordId1",
                "uniqueText": "alpha",
                "emailsField": {"primaryEmail": "alpha@example.com"},
                "phonesField": {"primaryPhoneNumber": "123456789", "primaryPhoneCallingCode": "+1"}
            },
            {
                "id": "recordId2",
                "uniqueText": "beta",
                "emailsField": {"primaryEmail": "beta@example.com"},
                "phonesField": {"primaryPhoneNumber": "123456789", "primaryPhoneCallingCode": "+32"}
            }
        ]))
    }

    fn email_group() -> ConflictingFieldGroup {
        group(
            &["emailsField"],
            vec![property(
                "emailsField.primaryEmail",
                "emailsFieldPrimaryEmail",
            )],
        )
    }

    fn phone_group() -> ConflictingFieldGroup {
        group(
            &["phonesField"],
            vec![
                property(
                    "phonesField.primaryPhoneNumber",
                    "phonesFieldPrimaryPhoneNumber",
                ),
                property(
                    "phonesField.primaryPhoneCallingCode",
                    "phonesFieldPrimaryPhoneCallingCode",
                ),
            ],
        )
    }

    fn id_group() -> ConflictingFieldGroup {
        group(&["id"], vec![property("id", "id")])
    }

    fn unique_text_group() -> ConflictingFieldGroup {
        group(&["uniqueText"], vec![property("uniqueText", "uniqueText")])
    }

    #[test]
    fn returns_the_matching_record_id_when_exactly_one_field_matches_one_existing_record() {
        let record = mv(json!({"emailsField": {"primaryEmail": "alpha@example.com"}}));
        let id = get_matching_record_id(&record, &[email_group()], &existing_records()).unwrap();
        assert_eq!(text(&id), Some("recordId1"));
    }

    #[test]
    fn returns_the_matching_record_id_when_every_composite_unique_field_matches_the_same_existing_record(
    ) {
        let record = mv(json!({
            "phonesField": {"primaryPhoneNumber": "123456789", "primaryPhoneCallingCode": "+32"}
        }));
        let id = get_matching_record_id(&record, &[phone_group()], &existing_records()).unwrap();
        assert_eq!(text(&id), Some("recordId2"));
    }

    #[test]
    fn returns_undefined_when_only_part_of_a_composite_unique_field_matches() {
        let record = mv(json!({
            "phonesField": {"primaryPhoneNumber": "123456789", "primaryPhoneCallingCode": "+33"}
        }));
        let id = get_matching_record_id(&record, &[phone_group()], &existing_records()).unwrap();
        assert_eq!(id, MergeValue::Undefined);
    }

    #[test]
    fn returns_undefined_when_no_existing_record_matches_any_conflicting_field() {
        let record = mv(json!({"emailsField": {"primaryEmail": "nobody@example.com"}}));
        let id = get_matching_record_id(&record, &[email_group()], &existing_records()).unwrap();
        assert_eq!(id, MergeValue::Undefined);
    }

    #[test]
    fn returns_the_matching_id_if_multiple_conflicting_fields_point_to_the_same_existing_record() {
        let record = mv(json!({"id": "recordId1", "uniqueText": "alpha"}));
        let id = get_matching_record_id(
            &record,
            &[id_group(), unique_text_group()],
            &existing_records(),
        )
        .unwrap();
        assert_eq!(text(&id), Some("recordId1"));
    }

    #[test]
    fn throws_when_conflicting_fields_match_different_existing_records() {
        let record = mv(json!({
            "uniqueText": "alpha",
            "emailsField": {"primaryEmail": "beta@example.com"}
        }));
        let groups = [unique_text_group(), email_group()];
        // expect(() => ...).toThrow() and the code of the caught error
        let error = get_matching_record_id(&record, &groups, &existing_records()).unwrap_err();
        assert_eq!(
            error.code(),
            &CommonQueryRunnerExceptionCode::UpsertMultipleMatchingRecordsConflict
        );
        assert_eq!(
            error.message(),
            "Multiple records found with the same unique field values for uniqueText (uniqueText: alpha); emailsField (emailsField.primaryEmail: beta@example.com). Cannot determine which record to update."
        );
    }

    #[test]
    fn ignores_deleted_records_for_a_unique_field_that_does_not_cover_them() {
        let groups = [ignoring(unique_text_group())];
        let deleted_record = mv(json!({
            "id": "deletedRecordId",
            "uniqueText": "alpha",
            "deletedAt": "2026-01-01T00:00:00.000Z"
        }));
        let record = mv(json!({"uniqueText": "alpha"}));
        assert_eq!(
            get_matching_record_id(&record, &groups, std::slice::from_ref(&deleted_record))
                .unwrap(),
            MergeValue::Undefined
        );
        let live = mv(json!({"id": "liveRecordId", "uniqueText": "alpha"}));
        let id = get_matching_record_id(&record, &groups, &[deleted_record, live]).unwrap();
        assert_eq!(text(&id), Some("liveRecordId"));
    }

    #[test]
    fn throws_when_the_id_targets_a_deleted_record_and_a_unique_field_matches_a_live_one() {
        let groups = [id_group(), ignoring(unique_text_group())];
        let existing = list(json!([
            {"id": "liveRecordId", "uniqueText": "alpha"},
            {"id": "deletedRecordId", "uniqueText": "alpha", "deletedAt": "2026-01-01T00:00:00.000Z"}
        ]));
        let record = mv(json!({"id": "deletedRecordId", "uniqueText": "alpha"}));
        assert!(get_matching_record_id(&record, &groups, &existing).is_err());
    }

    // ---- categorize-records.util.spec.ts: 3 `it` / 11 `expect` ---------------------------------------------------

    fn categorize_groups() -> Vec<ConflictingFieldGroup> {
        vec![id_group(), unique_text_group(), email_group()]
    }

    fn categorize_existing() -> Vec<MergeValue> {
        list(json!([
            {"id": "r1", "uniqueText": "alpha", "emailsField": {"primaryEmail": "alpha@example.com"}},
            {"id": "r2", "uniqueText": "beta", "emailsField": {"primaryEmail": "beta@example.com"}}
        ]))
    }

    fn json_list(values: &[MergeValue]) -> Value {
        Value::Array(values.iter().map(MergeValue::to_tagged).collect())
    }

    #[test]
    fn return_records_to_insert_only() {
        let records = list(json!([
            {"uniqueText": "gamma"},
            {"emailsField": {"primaryEmail": "nobody@example.com"}}
        ]));
        let (to_update, to_insert) =
            categorize_records(&records, &categorize_groups(), &categorize_existing()).unwrap();
        assert_eq!(to_update.len(), 0);
        assert_eq!(to_insert.len(), 2);
        assert_eq!(to_insert, records);
    }

    #[test]
    fn return_records_to_update_only() {
        let records = list(json!([
            {"uniqueText": "alpha", "name": "Updated A"},
            {"emailsField": {"primaryEmail": "beta@example.com"}, "name": "Updated B"}
        ]));
        let (to_update, to_insert) =
            categorize_records(&records, &categorize_groups(), &categorize_existing()).unwrap();
        assert_eq!(to_insert.len(), 0);
        assert_eq!(to_update.len(), 2);
        let mut ids: Vec<String> = to_update
            .iter()
            .map(|record| {
                text(record.optional_property("id"))
                    .unwrap_or_default()
                    .to_string()
            })
            .collect();
        ids.sort();
        assert_eq!(ids, ["r1", "r2"]);
        // expect.arrayContaining([objectContaining({id: 'r1', name: 'Updated A', uniqueText: 'alpha'}), objectContaining({id: 'r2', name: 'Updated B'})])
        let contains = |record: &MergeValue, expected: Value| {
            let Value::Object(expected) = expected else {
                panic!("an object")
            };
            expected
                .iter()
                .all(|(key, value)| tagged_eq(&record.optional_property(key).to_tagged(), value))
        };
        assert!(to_update.iter().any(|record| contains(
            record,
            json!({"id": "r1", "name": "Updated A", "uniqueText": "alpha"})
        )));
        assert!(to_update
            .iter()
            .any(|record| contains(record, json!({"id": "r2", "name": "Updated B"}))));
    }

    #[test]
    fn return_records_to_insert_and_update() {
        let records = list(json!([
            {"uniqueText": "alpha"},
            {"uniqueText": "gamma"},
            {"emailsField": {"primaryEmail": "beta@example.com"}}
        ]));
        let (to_update, to_insert) =
            categorize_records(&records, &categorize_groups(), &categorize_existing()).unwrap();
        assert_eq!(to_update.len(), 2);
        assert_eq!(to_insert.len(), 1);
        assert_eq!(to_insert[0].to_tagged(), json!({"uniqueText": "gamma"}));
        let has = |id: &str| {
            to_update
                .iter()
                .any(|record| text(record.optional_property("id")) == Some(id))
        };
        assert!(has("r1") && has("r2"));
        let r1 = to_update
            .iter()
            .find(|record| text(record.optional_property("id")) == Some("r1"))
            .unwrap();
        assert_eq!(text(r1.optional_property("uniqueText")), Some("alpha"));
        let _ = json_list(&to_update);
    }

    // ---- build-where-conditions.util.spec.ts: 12 `it` / 28 `expect` ----------------------------------------------

    fn where_records() -> Vec<MergeValue> {
        // record-3: uniqueText intentionally missing, `primaryEmail: undefined`
        vec![
            mv(
                json!({"id": "record-1", "uniqueText": "alpha", "emailsField": {"primaryEmail": "alpha@example.com"}}),
            ),
            mv(
                json!({"id": "record-2", "uniqueText": "beta", "emailsField": {"primaryEmail": "beta@example.com"}}),
            ),
            MergeValue::Object(vec![
                ("id".into(), MergeValue::String("record-3".into())),
                (
                    "emailsField".into(),
                    MergeValue::Object(vec![("primaryEmail".into(), MergeValue::Undefined)]),
                ),
            ]),
        ]
    }

    /// `{column: {type, value}}` of a condition (the spec reads `operator.type.toLowerCase()` and `.value`).
    fn condition_json(condition: &WhereCondition) -> Value {
        let mut map = serde_json::Map::new();
        for (column, operator) in condition {
            map.insert(
                column.clone(),
                match operator {
                    FindOperator::In(values) => json!({"type": "in", "value": json_list(values)}),
                    FindOperator::Equal(value) => {
                        json!({"type": "equal", "value": value.to_tagged()})
                    }
                    FindOperator::IsNull => json!({"type": "isNull"}),
                },
            );
        }
        Value::Object(map)
    }

    fn two_column_group() -> ConflictingFieldGroup {
        group(
            &["customerId", "environment"],
            vec![
                property("customerId", "customerId"),
                property("environment", "environment"),
            ],
        )
    }

    #[test]
    fn returns_empty_array_when_no_conflicting_fields_provided() {
        assert!(build_where_conditions(&where_records(), &[]).is_empty());
    }

    #[test]
    fn collapses_a_single_column_group_into_one_in_condition_with_defined_values() {
        let conditions = build_where_conditions(&where_records(), &[unique_text_group()]);
        assert_eq!(conditions.len(), 1);
        assert_eq!(
            condition_json(&conditions[0]),
            json!({"uniqueText": {"type": "in", "value": ["alpha", "beta"]}})
        );
    }

    #[test]
    fn deduplicates_values_within_a_single_column_in_condition() {
        let records =
            list(json!([{"uniqueText": "alpha"}, {"uniqueText": "alpha"}, {"uniqueText": "beta"}]));
        let conditions = build_where_conditions(&records, &[unique_text_group()]);
        assert_eq!(conditions.len(), 1);
        assert_eq!(
            condition_json(&conditions[0])["uniqueText"]["value"],
            json!(["alpha", "beta"])
        );
    }

    #[test]
    fn skips_adding_a_condition_when_all_values_for_a_field_are_undefined() {
        let records = list(json!([{"id": "1"}, {"id": "2"}]));
        assert!(build_where_conditions(&records, &[unique_text_group()]).is_empty());
    }

    #[test]
    fn collapses_a_nested_single_column_path_into_one_in_condition() {
        let conditions = build_where_conditions(&where_records(), &[email_group()]);
        assert_eq!(conditions.len(), 1);
        assert_eq!(
            condition_json(&conditions[0]),
            json!({"emailsFieldPrimaryEmail": {"type": "in", "value": ["alpha@example.com", "beta@example.com"]}})
        );
    }

    #[test]
    fn builds_one_in_condition_per_single_column_conflicting_field_group() {
        let conditions =
            build_where_conditions(&where_records(), &[unique_text_group(), email_group()]);
        assert_eq!(conditions.len(), 2);
        let mut first_keys: Vec<&str> = conditions
            .iter()
            .map(|condition| condition[0].0.as_str())
            .collect();
        first_keys.sort();
        assert_eq!(first_keys, ["emailsFieldPrimaryEmail", "uniqueText"]);
    }

    #[test]
    fn preserves_numeric_values_instead_of_coercing_them_to_strings() {
        let records = list(json!([{"externalId": 42}, {"externalId": 43}]));
        let group = group(&["externalId"], vec![property("externalId", "externalId")]);
        let conditions = build_where_conditions(&records, &[group]);
        assert_eq!(conditions.len(), 1);
        assert!(tagged_eq(
            &condition_json(&conditions[0])["externalId"]["value"],
            &json!([42, 43])
        ));
    }

    #[test]
    fn builds_composite_group_conditions_with_all_properties_anded_together_per_record() {
        let records = list(json!([
            {"customerId": "customer-1", "environment": "prod"},
            {"customerId": "customer-2", "environment": "staging"}
        ]));
        let conditions = build_where_conditions(&records, &[two_column_group()]);
        assert_eq!(conditions.len(), 2);
        assert_eq!(
            Value::Array(conditions.iter().map(condition_json).collect()),
            json!([
                {"customerId": {"type": "equal", "value": "customer-1"}, "environment": {"type": "equal", "value": "prod"}},
                {"customerId": {"type": "equal", "value": "customer-2"}, "environment": {"type": "equal", "value": "staging"}}
            ])
        );
    }

    #[test]
    fn skips_a_composite_group_for_a_record_missing_part_of_the_key() {
        let records = list(json!([
            {"customerId": "customer-1", "environment": "prod"},
            {"customerId": "customer-2"}
        ]));
        let conditions = build_where_conditions(&records, &[two_column_group()]);
        assert_eq!(conditions.len(), 1);
        assert_eq!(
            condition_json(&conditions[0]),
            json!({"customerId": {"type": "equal", "value": "customer-1"}, "environment": {"type": "equal", "value": "prod"}})
        );
    }

    #[test]
    fn deduplicates_identical_composite_conditions_across_records() {
        let records = list(json!([
            {"customerId": "customer-1", "environment": "prod"},
            {"customerId": "customer-1", "environment": "prod"}
        ]));
        let conditions = build_where_conditions(&records, &[two_column_group()]);
        assert_eq!(conditions.len(), 1);
        assert_eq!(
            condition_json(&conditions[0]),
            json!({"customerId": {"type": "equal", "value": "customer-1"}, "environment": {"type": "equal", "value": "prod"}})
        );
    }

    #[test]
    fn does_not_merge_distinct_composite_tuples_that_share_separator_like_characters() {
        let records = list(json!([
            {"customerId": "a:b", "environment": "c"},
            {"customerId": "a", "environment": "b:c"}
        ]));
        assert_eq!(
            build_where_conditions(&records, &[two_column_group()]).len(),
            2
        );
    }

    #[test]
    fn ors_single_column_and_composite_groups_together() {
        let records =
            list(json!([{"id": "record-1", "customerId": "customer-1", "environment": "prod"}]));
        let conditions = build_where_conditions(&records, &[id_group(), two_column_group()]);
        assert_eq!(conditions.len(), 2);
        let id_condition = conditions
            .iter()
            .find(|condition| condition.iter().any(|(column, _)| column == "id"))
            .unwrap();
        let composite = conditions
            .iter()
            .find(|condition| condition.iter().any(|(column, _)| column == "customerId"))
            .unwrap();
        assert_eq!(
            condition_json(id_condition),
            json!({"id": {"type": "in", "value": ["record-1"]}})
        );
        let composite = condition_json(composite);
        assert_eq!(composite["customerId"]["type"], "equal");
        assert_eq!(composite["environment"]["type"], "equal");
    }

    // ---- get-conflicting-fields.util.spec.ts: 7 `it` / 7 `expect` -------------------------------------------------

    fn field(id: &str, name: &str, field_type: FieldType) -> PortFieldMetadata {
        PortFieldMetadata {
            id: id.to_string(),
            universal_identifier: id.to_string(),
            name: name.to_string(),
            object_metadata_id: "objectMetadataId".to_string(),
            field_type,
            is_nullable: false,
            relation_target_object_metadata_id: None,
            morph_id: None,
            settings: PortFieldSettings::default(),
        }
    }

    fn index(id: &str, is_unique: bool, fields: &[(&str, f64, Option<&str>)]) -> PortIndexMetadata {
        PortIndexMetadata {
            id: id.to_string(),
            is_unique,
            index_where_clause: None,
            flat_index_field_metadatas: fields
                .iter()
                .map(
                    |(field_id, order, sub)| crate::port_metadata::PortIndexFieldMetadata {
                        field_metadata_id: field_id.to_string(),
                        sub_field_name: sub.map(String::from),
                        order: *order,
                    },
                )
                .collect(),
        }
    }

    fn conflicting(
        fields: Vec<PortFieldMetadata>,
        indexes: Vec<PortIndexMetadata>,
    ) -> Vec<ConflictingFieldGroup> {
        let object = PortObjectMetadata {
            id: "objectMetadataId".to_string(),
            name_singular: "testObject".to_string(),
            field_ids: fields.iter().map(|field| field.id.clone()).collect(),
        };
        let index_ids: Vec<String> = indexes.iter().map(|index| index.id.clone()).collect();
        let fields_by_id = fields.into_iter().map(|f| (f.id.clone(), f)).collect();
        let indexes_by_id = indexes.into_iter().map(|i| (i.id.clone(), i)).collect();
        get_conflicting_fields(&object, &index_ids, &fields_by_id, &indexes_by_id)
    }

    fn id_conflict() -> ConflictingFieldGroup {
        group(&["id"], vec![property("id", "id")])
    }

    #[test]
    fn returns_id_and_single_field_unique_index_conflicts() {
        let result = conflicting(
            vec![
                field("id-field-id", "id", FieldType::Uuid),
                field("unique-text-id", "uniqueText", FieldType::Text),
            ],
            vec![index(
                "unique-text-index",
                true,
                &[("unique-text-id", 0.0, None)],
            )],
        );
        // expect.arrayContaining
        assert!(result.contains(&id_conflict()));
        assert!(result.contains(&group(
            &["uniqueText"],
            vec![property("uniqueText", "uniqueText")]
        )));
    }

    #[test]
    fn returns_composite_field_with_included_unique_property_using_full_path_and_computed_column() {
        let result = conflicting(
            vec![
                field("id-field-id", "id", FieldType::Uuid),
                field("emails-id", "emailsField", FieldType::Emails),
            ],
            vec![index("emails-index", true, &[("emails-id", 0.0, None)])],
        );
        assert!(result.contains(&id_conflict()));
        assert!(result.contains(&email_group()));
    }

    #[test]
    fn returns_every_included_unique_property_for_phone_composite_fields() {
        let result = conflicting(
            vec![
                field("id-field-id", "id", FieldType::Uuid),
                field("phones-id", "phonesField", FieldType::Phones),
            ],
            vec![index("phones-index", true, &[("phones-id", 0.0, None)])],
        );
        assert_eq!(
            result,
            vec![
                id_conflict(),
                group(
                    &["phonesField"],
                    vec![
                        property(
                            "phonesField.primaryPhoneNumber",
                            "phonesFieldPrimaryPhoneNumber"
                        ),
                        property(
                            "phonesField.primaryPhoneCountryCode",
                            "phonesFieldPrimaryPhoneCountryCode"
                        ),
                        property(
                            "phonesField.primaryPhoneCallingCode",
                            "phonesFieldPrimaryPhoneCallingCode"
                        ),
                    ]
                ),
            ]
        );
    }

    #[test]
    fn skips_composite_unique_index_without_included_unique_property() {
        let result = conflicting(
            vec![
                field("id-field-id", "id", FieldType::Uuid),
                field("address-id", "addressField", FieldType::Address),
            ],
            vec![index("address-index", true, &[("address-id", 0.0, None)])],
        );
        assert_eq!(result, vec![id_conflict()]);
    }

    #[test]
    fn ignores_non_unique_indexes() {
        let result = conflicting(
            vec![
                field("id-field-id", "id", FieldType::Uuid),
                field("unique-text-id", "uniqueText", FieldType::Text),
            ],
            vec![index(
                "non-unique-index",
                false,
                &[("unique-text-id", 0.0, None)],
            )],
        );
        assert_eq!(result, vec![id_conflict()]);
    }

    #[test]
    fn returns_a_single_group_with_every_column_of_a_composite_multi_field_unique_index_ordered() {
        let result = conflicting(
            vec![
                field("id-field-id", "id", FieldType::Uuid),
                field("unique-text-id", "uniqueText", FieldType::Text),
                field("other-text-id", "otherText", FieldType::Text),
            ],
            vec![index(
                "composite-index",
                true,
                &[("other-text-id", 1.0, None), ("unique-text-id", 0.0, None)],
            )],
        );
        assert!(result.contains(&group(
            &["uniqueText", "otherText"],
            vec![
                property("uniqueText", "uniqueText"),
                property("otherText", "otherText")
            ]
        )));
    }

    #[test]
    fn resolves_relation_fields_to_their_join_column_in_a_composite_unique_index() {
        let mut company = field("company-relation-id", "company", FieldType::Relation);
        company.settings.relation_type = Some(RelationType::ManyToOne);
        let result = conflicting(
            vec![
                field("id-field-id", "id", FieldType::Uuid),
                company,
                field("unique-text-id", "uniqueText", FieldType::Text),
            ],
            vec![index(
                "company-text-index",
                true,
                &[
                    ("company-relation-id", 0.0, None),
                    ("unique-text-id", 1.0, None),
                ],
            )],
        );
        assert!(result.contains(&group(
            &["company", "uniqueText"],
            vec![
                property("companyId", "companyId"),
                property("uniqueText", "uniqueText")
            ]
        )));
    }

    // ---- own -------------------------------------------------------------------------------------------------------

    #[test]
    fn short_and_odd_inputs_do_not_panic() {
        let empty = MergeValue::Object(vec![]);
        assert_eq!(get_value_from_path(&empty, ""), MergeValue::Undefined);
        assert_eq!(get_value_from_path(&empty, "."), MergeValue::Undefined);
        assert_eq!(get_value_from_path(&empty, "a."), MergeValue::Undefined);
        assert_eq!(
            get_matching_record_id(&empty, &[], &[]).unwrap(),
            MergeValue::Undefined
        );
        // a group without properties matches the first candidate (every() of nothing is true)
        let existing = list(json!([{"id": "first"}]));
        let id = get_matching_record_id(&empty, &[group(&[], vec![])], &existing).unwrap();
        assert_eq!(text(&id), Some("first"));
        assert!(build_where_conditions(&[], &[group(&[], vec![])]).is_empty());
        assert_eq!(
            build_where_conditions(&[empty], &[group(&[], vec![])]),
            vec![vec![]]
        );
        assert!(conflicting(vec![], vec![]).is_empty());
    }

    #[test]
    fn deleted_at_column_collisions_follow_js_key_assignment() {
        // single column `deletedAt` in an ignoring group: the IsNull overwrites the IN in place
        let records = list(json!([{"deletedAt": "x"}]));
        let g = ignoring(group(
            &["deletedAt"],
            vec![property("deletedAt", "deletedAt")],
        ));
        let conditions = build_where_conditions(&records, &[g]);
        assert_eq!(
            condition_json(&conditions[0]),
            json!({"deletedAt": {"type": "isNull"}})
        );
    }

    #[test]
    fn composite_keys_collapse_nan_and_infinity_like_json_stringify() {
        let g = two_column_group();
        let records = vec![
            MergeValue::Object(vec![
                ("customerId".into(), MergeValue::Number(f64::NAN)),
                ("environment".into(), MergeValue::String("x".into())),
            ]),
            MergeValue::Object(vec![
                ("customerId".into(), MergeValue::Number(f64::INFINITY)),
                ("environment".into(), MergeValue::String("x".into())),
            ]),
        ];
        assert_eq!(build_where_conditions(&records, &[g]).len(), 1);
    }

    /// The golden test: every row of upsert-matching.json.
    #[test]
    fn golden_upsert_matching() {
        use crate::golden::{self, Outcome};

        let golden = golden::load(include_str!(
            "../../../contract/js-golden/upsert-matching.json"
        ));
        let one = MergeValue::from_tagged;
        let many = |value: &Value| -> Vec<MergeValue> {
            match MergeValue::from_tagged(value) {
                MergeValue::Array(items) => items,
                other => panic!("not an array: {other:?}"),
            }
        };
        let groups_of = |value: &Value| -> Vec<ConflictingFieldGroup> {
            value
                .as_array()
                .into_iter()
                .flatten()
                .map(|g| ConflictingFieldGroup {
                    base_fields: g["baseFields"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .map(|name| name.as_str().unwrap_or_default().to_string())
                        .collect(),
                    conflicting_properties: g["conflictingProperties"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .map(|p| ConflictingProperty {
                            full_path: p["fullPath"].as_str().unwrap_or_default().to_string(),
                            column: p["column"].as_str().unwrap_or_default().to_string(),
                            field_type: FieldType::from_upstream(
                                p["fieldType"].as_str().unwrap_or("TEXT"),
                            ),
                        })
                        .collect(),
                    is_ignoring_deleted_records: g
                        .get("isIgnoringDeletedRecords")
                        .is_some_and(|flag| MergeValue::from_tagged(flag).is_truthy()),
                })
                .collect()
        };
        let group_json = |g: &ConflictingFieldGroup| -> Value {
            let mut object = serde_json::Map::new();
            object.insert("baseFields".into(), json!(g.base_fields));
            object.insert(
                "conflictingProperties".into(),
                Value::Array(
                    g.conflicting_properties
                        .iter()
                        .map(|p| json!({"fullPath": p.full_path, "column": p.column, "fieldType": p.field_type.as_upstream()}))
                        .collect(),
                ),
            );
            if g.is_ignoring_deleted_records {
                object.insert("isIgnoringDeletedRecords".into(), json!(true));
            }
            Value::Object(object)
        };
        let operator_json = |operator: &FindOperator| match operator {
            FindOperator::In(values) => json!({"type": "in", "value": json_list(values)}),
            FindOperator::Equal(value) => json!({"type": "equal", "value": value.to_tagged()}),
            FindOperator::IsNull => json!({"type": "isNull"}),
        };
        let stats = golden::replay("upsert-matching", &golden, |row| {
            let input = &row.input;
            let output: Result<Value, CommonQueryRunnerException> = match row
                .function
                .as_deref()
                .unwrap_or_default()
            {
                "getValueFromPath" => Ok(get_value_from_path(
                    &one(&input["record"]),
                    input["path"].as_str().unwrap_or_default(),
                )
                .to_tagged()),
                "getMatchingRecordId" => get_matching_record_id(
                    &one(&input["record"]),
                    &groups_of(&input["conflictingFieldGroups"]),
                    &many(&input["existingRecords"]),
                )
                .map(|id| id.to_tagged()),
                "categorizeRecords" => categorize_records(
                    &many(&input["records"]),
                    &groups_of(&input["conflictingFieldGroups"]),
                    &many(&input["existingRecords"]),
                )
                .map(|(to_update, to_insert)| {
                    json!({"recordsToUpdate": json_list(&to_update), "recordsToInsert": json_list(&to_insert)})
                }),
                "buildWhereConditions" => Ok(Value::Array(
                    build_where_conditions(
                        &many(&input["records"]),
                        &groups_of(&input["conflictingFieldGroups"]),
                    )
                    .iter()
                    .map(|condition| {
                        Value::Array(
                            condition
                                .iter()
                                .map(|(column, operator)| json!([column, operator_json(operator)]))
                                .collect(),
                        )
                    })
                    .collect(),
                )),
                "getConflictingFields" => {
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
                        let mut port = field(
                            &id,
                            f["name"].as_str().unwrap_or_default(),
                            FieldType::from_upstream(f["type"].as_str().unwrap_or_default()),
                        );
                        port.universal_identifier = f
                            .get("universalIdentifier")
                            .and_then(Value::as_str)
                            .unwrap_or(&id)
                            .to_string();
                        port.morph_id = f.get("morphId").and_then(Value::as_str).map(String::from);
                        port.settings.relation_type = relation_type;
                        fields_by_id.insert(id, port);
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
                                    .map(|f| crate::port_metadata::PortIndexFieldMetadata {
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
                    let strings = |value: &Value| -> Vec<String> {
                        value
                            .as_array()
                            .into_iter()
                            .flatten()
                            .map(|id| id.as_str().unwrap_or_default().to_string())
                            .collect()
                    };
                    let object = PortObjectMetadata {
                        id: "o".to_string(),
                        name_singular: String::new(),
                        field_ids: strings(&input["object"]["fieldIds"]),
                    };
                    let groups = get_conflicting_fields(
                        &object,
                        &strings(&input["object"]["indexMetadataIds"]),
                        &fields_by_id,
                        &indexes_by_id,
                    );
                    Ok(Value::Array(groups.iter().map(group_json).collect()))
                }
                other => return Outcome::Unsupported(format!("function {other:?}")),
            };
            match output {
                Ok(value) => Outcome::Output(value),
                Err(error) => Outcome::Throws {
                    message: error.message().to_string(),
                    code: Some(error.code().as_str().to_string()),
                    user_friendly_message: Some(error.user_friendly_message().to_string()),
                },
            }
        });
        assert_eq!(stats.replayed, 1067);
        assert_eq!(stats.not_expressible, 0);
    }
}
