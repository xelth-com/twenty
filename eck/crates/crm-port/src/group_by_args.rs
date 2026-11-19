//! Q-036 `group_by_args`: validation of `groupBy` arguments.
//!
//! Ports:
//! - `packages/twenty-server/src/engine/api/common/common-args-processors/group-by-arg-processor/group-by-arg-processor.service.ts`
//!   -> [`process`] (`GroupByArgProcessorService.process`), [`get_available_aggregations`],
//!   [`validate_aggregate_field_keys_or_throw`], [`resolve_tool_aggregate_field_key_or_throw`]
//! - `.../utils/validate-and-transform-group-by-fields-or-throw.util.ts` ->
//!   [`validate_and_transform_group_by_fields_or_throw`]
//! - `.../utils/validate-and-transform-relation-group-by-field-or-throw.util.ts` (private helpers of the above)
//! - `.../utils/is-group-by-date-field-definition.util.ts` -> [`is_group_by_date_field_definition`]
//! - `.../utils/is-relation-nested-field-supported-in-group-by.util.ts` ->
//!   [`is_relation_nested_field_supported_in_group_by`]
//! - `.../utils/validate-single-key-for-group-by-or-throw.util.ts` (private helper)
//! - `.../types/date-field-group-by-definition.type.ts`, `common-query-runners/types/group-by-field.type.ts` ->
//!   [`GroupByField`]
//! - `packages/twenty-shared/src/utils/fieldMetadata/isFieldMetadataSupportedInGroupBy.ts` ->
//!   [`is_field_metadata_supported_in_group_by`] (with `shouldExcludeFieldFromAgentToolSchema.ts`,
//!   `constants/ExcludedFieldNamesFromAgentToolSchema.ts` = `deletedAt`, `searchVector`, `createdBy`, plus `id`;
//!   `constants/FieldMetadataTypesNotSupportedInGroupBy.ts` = TS_VECTOR, RAW_JSON, FILES, POSITION)
//! - `.../isCompositePropertySupportedInGroupBy.ts` -> [`is_composite_property_supported_in_group_by`]
//! - `.../isFieldMetadataArrayKind.ts` -> [`is_field_metadata_array_kind`]
//! - `packages/twenty-shared/src/types/ObjectRecordGroupByDateGranularity.ts` -> [`GROUP_BY_DATE_GRANULARITIES`]
//! - `field-metadata/utils/get-groupable-sub-fields-for-composite-type.util.ts` ->
//!   [`get_groupable_sub_fields_for_composite_type`]
//! - `core-modules/record-crud/utils/resolve-aggregate-field-key.util.ts` (private `resolve_aggregate_field_key`)
//!
//! The group-by input is a [`JsTree`] (an `undefined`-valued member is a PRESENT key: `{unnest: undefined}` is
//! rejected as an unnest definition, not read as an absent one).
//!
//! JS behaviour that leaks in (pinned by `group-by-args.json`): `for (const x of groupBy)` over a non-iterable throws
//! `TypeError: groupBy is not iterable` (a string iterates its characters); `Object.keys` of null throws
//! `Cannot convert undefined or null to object`; a RELATION / MORPH_RELATION field with null or missing `settings`
//! throws `Cannot read properties of null (reading 'relationType')` (also from `buildFieldMapsFromFlatObjectMetadata`,
//! so such a field in the object makes every call throw); a relation groupBy with no nested key reads
//! `fieldIdByName[undefined]`, i.e. a field named `undefined`, and names the nested field `undefined`; a composite
//! definition `{}` has no key to validate and adds NO group; `validateAggregateFieldKeysOrThrow` reads
//! `availableAggregations[key]` on a plain object, so `constructor` or `toString` count as available.
//!
//! Not covered: a field named `__proto__`, non-JSON members (functions, Dates).

use crate::available_aggregations::{
    get_available_aggregations_from_object_fields, AggregateOperation, AggregationInputField,
    AggregationMap,
};
use crate::composite_type_definitions::{
    composite_type_definition, CompositeHidden, CompositeProperty,
};
use crate::filter_arg_processor::{build_field_maps, lookup, MapEntry};
use crate::graphql_ast_helpers::GqlError;
use crate::js::js_truthy;
use crate::js_inspect::{array_index, JsTree};
use crate::port_errors::{
    CommonQueryRunnerException, CommonQueryRunnerExceptionCode, STANDARD_ERROR_MESSAGE,
};
use crate::tail_metadata::{TailField, TailObject};
use crm_core::metadata::FieldType;
use serde_json::{Map, Value};
use std::collections::{HashMap, HashSet};

/// `Object.values(ObjectRecordGroupByDateGranularity)`.
pub const GROUP_BY_DATE_GRANULARITIES: [&str; 9] = [
    "DAY",
    "MONTH",
    "QUARTER",
    "YEAR",
    "WEEK",
    "DAY_OF_THE_WEEK",
    "MONTH_OF_THE_YEAR",
    "QUARTER_OF_THE_YEAR",
    "NONE",
];

/// `GroupByField` (`GroupByRegularField | GroupByDateField | GroupByRelationField`): the members that are set; an
/// `undefined` member of upstream's object is `None`.
#[derive(Debug, Clone, PartialEq)]
pub struct GroupByField<'a> {
    pub field_metadata: &'a TailField,
    pub nested_field_metadata: Option<&'a TailField>,
    pub sub_field_name: Option<String>,
    pub nested_sub_field_name: Option<String>,
    /// `Some(true)` only: upstream sets `shouldUnnest` on unnest groupings and leaves the key out otherwise.
    pub should_unnest: Option<bool>,
    pub date_granularity: Option<String>,
    /// Taken unvalidated from the definition (`weekStartDay`, `timeZone`).
    pub week_start_day: Option<Value>,
    pub time_zone: Option<Value>,
}

impl<'a> GroupByField<'a> {
    fn of(field_metadata: &'a TailField) -> Self {
        GroupByField {
            field_metadata,
            nested_field_metadata: None,
            sub_field_name: None,
            nested_sub_field_name: None,
            should_unnest: None,
            date_granularity: None,
            week_start_day: None,
            time_zone: None,
        }
    }

    /// The comparison form of the golden file: field ids instead of field metadata, undefined members left out.
    pub fn to_json(&self) -> Value {
        let mut out = Map::new();
        out.insert(
            "fieldMetadataId".into(),
            Value::String(self.field_metadata.id.clone()),
        );
        if let Some(nested) = self.nested_field_metadata {
            out.insert(
                "nestedFieldMetadataId".into(),
                Value::String(nested.id.clone()),
            );
        }
        if let Some(name) = &self.sub_field_name {
            out.insert("subFieldName".into(), Value::String(name.clone()));
        }
        if let Some(name) = &self.nested_sub_field_name {
            out.insert("nestedSubFieldName".into(), Value::String(name.clone()));
        }
        if let Some(granularity) = &self.date_granularity {
            out.insert("dateGranularity".into(), Value::String(granularity.clone()));
        }
        if let Some(value) = &self.week_start_day {
            out.insert("weekStartDay".into(), value.clone());
        }
        if let Some(value) = &self.time_zone {
            out.insert("timeZone".into(), value.clone());
        }
        if let Some(unnest) = self.should_unnest {
            out.insert("shouldUnnest".into(), Value::Bool(unnest));
        }
        Value::Object(out)
    }
}

fn invalid_query_input(message: String) -> GqlError {
    CommonQueryRunnerException::new(
        message,
        CommonQueryRunnerExceptionCode::InvalidQueryInput,
        STANDARD_ERROR_MESSAGE,
    )
    .into()
}

fn internal_server_error(message: String) -> GqlError {
    CommonQueryRunnerException::new(
        message,
        CommonQueryRunnerExceptionCode::InternalServerError,
        STANDARD_ERROR_MESSAGE,
    )
    .into()
}

// ---- JS object helpers over JsTree -----------------------------------------------------------------------------

fn is_plain_object(value: &JsTree) -> bool {
    matches!(value, JsTree::Object(_))
}

/// `Object.keys(value)`.
fn js_keys(value: &JsTree) -> Result<Vec<String>, GqlError> {
    match value {
        JsTree::Undefined | JsTree::Null => Err(GqlError::Type(
            "Cannot convert undefined or null to object".to_string(),
        )),
        JsTree::Object(entries) => Ok(entries.iter().map(|(key, _)| key.clone()).collect()),
        JsTree::Array(items) => Ok((0..items.len()).map(|index| index.to_string()).collect()),
        JsTree::String(text) => Ok((0..text.chars().count())
            .map(|index| index.to_string())
            .collect()),
        JsTree::Bool(_) | JsTree::Number(_) => Ok(Vec::new()),
    }
}

/// `value[key]` for a key that `Object.keys(value)` returned.
fn js_get(value: &JsTree, key: &str) -> JsTree {
    match value {
        JsTree::Object(entries) => entries
            .iter()
            .find(|(candidate, _)| candidate == key)
            .map_or(JsTree::Undefined, |(_, item)| item.clone()),
        JsTree::Array(items) => array_index(key)
            .and_then(|index| items.get(index as usize))
            .cloned()
            .unwrap_or(JsTree::Undefined),
        JsTree::String(text) => array_index(key)
            .and_then(|index| text.chars().nth(index as usize))
            .map_or(JsTree::Undefined, |c| JsTree::String(c.to_string())),
        _ => JsTree::Undefined,
    }
}

fn has_key(value: &JsTree, key: &str) -> bool {
    matches!(value, JsTree::Object(entries) if entries.iter().any(|(candidate, _)| candidate == key))
}

fn is_true(value: &JsTree) -> bool {
    matches!(value, JsTree::Bool(true))
}

/// A tree member as a JSON value for `weekStartDay` / `timeZone` (`undefined` is `None`).
fn tree_to_json(value: &JsTree) -> Option<Value> {
    Some(match value {
        JsTree::Undefined => return None,
        JsTree::Null => Value::Null,
        JsTree::Bool(boolean) => Value::Bool(*boolean),
        JsTree::Number(number) => crate::js::JsValue::Number(*number).to_json(),
        JsTree::String(text) => Value::String(text.clone()),
        JsTree::Array(items) => Value::Array(
            items
                .iter()
                .map(|item| tree_to_json(item).unwrap_or(Value::Null))
                .collect(),
        ),
        JsTree::Object(entries) => Value::Object(
            entries
                .iter()
                .filter_map(|(key, item)| tree_to_json(item).map(|json| (key.clone(), json)))
                .collect(),
        ),
    })
}

fn validate_single_key_for_group_by_or_throw(
    group_by_keys: &[String],
    error_message: &str,
) -> Result<(), GqlError> {
    if group_by_keys.len() > 1 {
        return Err(invalid_query_input(error_message.to_string()));
    }
    Ok(())
}

// ---- twenty-shared helpers -------------------------------------------------------------------------------------

/// `isFieldMetadataArrayKind`: MULTI_SELECT or ARRAY.
pub fn is_field_metadata_array_kind(field_type: &FieldType) -> bool {
    matches!(field_type, FieldType::MultiSelect | FieldType::Array)
}

/// `isFieldMetadataSupportedInGroupBy`. `is_system` is the truthiness of the field's `isSystem`
/// (`excludedFieldNames.includes(fieldName) || isSystem`); `relation_type` is `settings.relationType` of a
/// relation field, `None` for `null` / `undefined`.
pub fn is_field_metadata_supported_in_group_by(
    field_type: &FieldType,
    name: &str,
    is_system: bool,
    relation_type: Option<&str>,
) -> bool {
    let is_always_groupable_system_field = (matches!(name, "createdAt" | "updatedAt")
        && matches!(field_type, FieldType::Date | FieldType::DateTime))
        || (matches!(name, "createdBy" | "updatedBy") && *field_type == FieldType::Actor);

    // shouldExcludeFieldFromAgentToolSchema: the excluded names, `id` (excludeId defaults to true) or isSystem
    if !is_always_groupable_system_field
        && (matches!(name, "deletedAt" | "searchVector" | "createdBy" | "id") || is_system)
    {
        return false;
    }

    if matches!(field_type, FieldType::Relation | FieldType::MorphRelation)
        && relation_type == Some("ONE_TO_MANY")
    {
        return false;
    }

    !matches!(
        field_type,
        FieldType::TsVector | FieldType::RawJson | FieldType::Files | FieldType::Position
    )
}

/// `isCompositePropertySupportedInGroupBy`: not hidden (`hidden !== true`) and not RAW_JSON.
pub fn is_composite_property_supported_in_group_by(property: &CompositeProperty) -> bool {
    property.hidden != CompositeHidden::Fully && property.field_type != FieldType::RawJson
}

/// `getGroupableSubFieldsForCompositeType`: the names of the groupable sub-fields, `None` for a type that is not a
/// composite.
pub fn get_groupable_sub_fields_for_composite_type(
    field_type: &FieldType,
    exclude_deprecated: bool,
) -> Option<Vec<&'static str>> {
    let definition = composite_type_definition(field_type)?;
    Some(
        definition
            .properties
            .iter()
            .filter(|property| {
                is_composite_property_supported_in_group_by(property)
                    && !(exclude_deprecated && property.deprecation_reason.is_some())
            })
            .map(|property| property.name)
            .collect(),
    )
}

// ---- date definitions, relation helpers -------------------------------------------------------------------------

/// `isGroupByDateFieldDefinition`: a plain object whose `granularity` is a string of the granularity enum.
pub fn is_group_by_date_field_definition(definition: &JsTree) -> bool {
    if !is_plain_object(definition) {
        return false;
    }
    match js_get(definition, "granularity") {
        JsTree::String(granularity) => GROUP_BY_DATE_GRANULARITIES.contains(&granularity.as_str()),
        _ => false,
    }
}

/// `field.settings.relationType` of a flat field known to be a (non-head) relation: reading `settings` of
/// null / undefined throws upstream's TypeError.
pub(crate) fn settings_relation_type(field: &TailField) -> Result<Option<String>, GqlError> {
    match field.attribute("settings") {
        None => Err(GqlError::Type(
            "Cannot read properties of undefined (reading 'relationType')".to_string(),
        )),
        Some(Value::Null) => Err(GqlError::Type(
            "Cannot read properties of null (reading 'relationType')".to_string(),
        )),
        Some(settings) => Ok(settings
            .get("relationType")
            .and_then(Value::as_str)
            .map(String::from)),
    }
}

/// `isMorphOrRelationFlatFieldMetadata(field) ? field.settings.relationType : null`.
fn relation_type_of(field: &TailField) -> Result<Option<String>, GqlError> {
    if field.is_morph_or_relation() {
        settings_relation_type(field)
    } else {
        Ok(None)
    }
}

fn is_system(field: &TailField) -> bool {
    js_truthy(field.attribute("isSystem"))
}

/// `isRelationNestedFieldSupportedInGroupBy`.
pub fn is_relation_nested_field_supported_in_group_by(
    nested_field_name: &str,
    nested_field_metadata: &TailField,
) -> Result<bool, GqlError> {
    if nested_field_name == "id" {
        return Ok(true);
    }
    let relation_type = relation_type_of(nested_field_metadata)?;
    Ok(is_field_metadata_supported_in_group_by(
        &nested_field_metadata.field_type,
        &nested_field_metadata.name,
        is_system(nested_field_metadata),
        relation_type.as_deref(),
    ))
}

struct Context<'a> {
    objects: &'a HashMap<String, TailObject>,
    fields: &'a HashMap<String, TailField>,
}

struct NestedDetails<'a> {
    definition: JsTree,
    field: &'a TailField,
    name: Option<String>,
}

fn get_nested_field_metadata_details<'a>(
    field_name: &str,
    field_metadata: &TailField,
    definition: &JsTree,
    context: &Context<'a>,
) -> Result<NestedDetails<'a>, GqlError> {
    if !is_plain_object(definition) {
        return Err(invalid_query_input(format!(
            "Invalid groupBy definition for relation field \"{field_name}\""
        )));
    }

    let Some(target_id) = field_metadata.relation_target_object_metadata_id.as_deref() else {
        return Err(internal_server_error(format!(
            "Relation target object metadata id not found for field {}",
            field_metadata.name
        )));
    };

    let Some(target_object_metadata) = context.objects.get(target_id) else {
        return Err(internal_server_error(format!(
            "Target object metadata not found for relation field {}",
            field_metadata.name
        )));
    };

    let nested_field_names = js_keys(definition)?;
    validate_single_key_for_group_by_or_throw(
        &nested_field_names,
        "You cannot provide multiple nested fields in one relation GroupByInput, split them into multiple GroupByInput",
    )?;

    let nested_field_name = nested_field_names.first().cloned();
    let maps = build_field_maps(context.fields, target_object_metadata)?;
    // `fieldIdByName[undefined]` reads the property named "undefined"
    let key = nested_field_name.as_deref().unwrap_or("undefined");
    let nested_field = match lookup(&maps.field_id_by_name, key) {
        Some(MapEntry::Id(id)) => context.fields.get(id),
        _ => None,
    };
    let Some(nested_field) = nested_field else {
        return Err(invalid_query_input(format!(
            "Nested field \"{key}\" not found in target object \"{}\"",
            target_object_metadata.name_singular
        )));
    };

    if !is_relation_nested_field_supported_in_group_by(key, nested_field)? {
        return Err(invalid_query_input(format!(
            "Nested field \"{key}\" is not supported in groupBy"
        )));
    }

    if nested_field.field_type == FieldType::Relation {
        return Err(invalid_query_input(format!(
            "Cannot group by a relation field of the relation field: \"{key}\" is a relation field of \"{}\"",
            target_object_metadata.name_singular
        )));
    }

    Ok(NestedDetails {
        definition: js_get(definition, key),
        field: nested_field,
        name: nested_field_name,
    })
}

fn validate_and_transform_nested_composite_field_or_throw<'a>(
    nested_definition: &JsTree,
    nested_field_name: &str,
    field_metadata: &'a TailField,
    nested_field_metadata: &'a TailField,
    group_by_fields: &mut Vec<GroupByField<'a>>,
) -> Result<(), GqlError> {
    if !is_plain_object(nested_definition) {
        return Err(invalid_query_input(format!(
            "Composite field \"{nested_field_name}\" requires a subfield to be specified"
        )));
    }

    let composite_sub_fields = js_keys(nested_definition)?;
    validate_single_key_for_group_by_or_throw(
        &composite_sub_fields,
        "You cannot provide multiple composite subfields in one GroupByInput, split them into multiple GroupByInput",
    )?;

    // `compositeSubFields[0]` of an empty list is undefined: `includes(undefined)` is false
    let nested_sub_field_name = composite_sub_fields.first();
    let supported =
        get_groupable_sub_fields_for_composite_type(&nested_field_metadata.field_type, false);
    let is_supported = match (&supported, nested_sub_field_name) {
        (Some(list), Some(name)) => {
            list.contains(&name.as_str()) && is_true(&js_get(nested_definition, name))
        }
        _ => false,
    };
    let Some(nested_sub_field_name) = nested_sub_field_name.filter(|_| is_supported) else {
        return Err(invalid_query_input(format!(
            "Composite subfield \"{}\" is not supported in groupBy for \"{nested_field_name}\"",
            nested_sub_field_name.map_or("undefined", String::as_str)
        )));
    };

    let mut group_by_field = GroupByField::of(field_metadata);
    group_by_field.nested_field_metadata = Some(nested_field_metadata);
    group_by_field.nested_sub_field_name = Some(nested_sub_field_name.clone());
    group_by_fields.push(group_by_field);
    Ok(())
}

fn validate_and_transform_relation_group_by_field_or_throw<'a>(
    field_name: &str,
    field_metadata: &'a TailField,
    definition: &JsTree,
    context: &Context<'a>,
    group_by_fields: &mut Vec<GroupByField<'a>>,
) -> Result<(), GqlError> {
    let details =
        get_nested_field_metadata_details(field_name, field_metadata, definition, context)?;
    let nested_field_metadata = details.field;
    let nested_text = details.name.as_deref().unwrap_or("undefined");

    if matches!(
        nested_field_metadata.field_type,
        FieldType::Date | FieldType::DateTime
    ) && is_group_by_date_field_definition(&details.definition)
    {
        let mut group_by_field = GroupByField::of(field_metadata);
        group_by_field.nested_field_metadata = Some(nested_field_metadata);
        fill_date(&mut group_by_field, &details.definition);
        group_by_fields.push(group_by_field);
        return Ok(());
    }

    if nested_field_metadata.field_type.is_composite() {
        return validate_and_transform_nested_composite_field_or_throw(
            &details.definition,
            nested_text,
            field_metadata,
            nested_field_metadata,
            group_by_fields,
        );
    }

    if is_true(&details.definition) {
        let mut group_by_field = GroupByField::of(field_metadata);
        group_by_field.nested_field_metadata = Some(nested_field_metadata);
        group_by_fields.push(group_by_field);
        return Ok(());
    }

    Err(invalid_query_input(format!(
        "Invalid groupBy definition for nested field \"{field_name}.{nested_text}\""
    )))
}

fn fill_date(group_by_field: &mut GroupByField<'_>, definition: &JsTree) {
    if let JsTree::String(granularity) = js_get(definition, "granularity") {
        group_by_field.date_granularity = Some(granularity);
    }
    group_by_field.week_start_day = tree_to_json(&js_get(definition, "weekStartDay"));
    group_by_field.time_zone = tree_to_json(&js_get(definition, "timeZone"));
}

fn get_field_metadata_for_group_by_or_throw<'a>(
    field_name: &str,
    field_maps: &crate::filter_arg_processor::FieldMaps,
    fields: &'a HashMap<String, TailField>,
) -> Result<&'a TailField, GqlError> {
    // `fieldIdByName[name] || fieldIdByJoinColumnName[name]`: an empty id is falsy
    fn truthy(entry: Option<MapEntry<'_>>) -> Option<MapEntry<'_>> {
        match entry {
            Some(MapEntry::Id("")) => None,
            other => other,
        }
    }
    let entry = truthy(lookup(&field_maps.field_id_by_name, field_name))
        .or_else(|| truthy(lookup(&field_maps.field_id_by_join_column_name, field_name)));
    let field = match entry {
        Some(MapEntry::Id(id)) => fields.get(id),
        _ => None,
    };
    field.ok_or_else(|| invalid_query_input(format!("Unidentified field in groupBy: {field_name}")))
}

fn validate_and_transform_composite_group_by_definition_or_throw<'a>(
    field_name: &str,
    field_metadata: &'a TailField,
    definition: &JsTree,
    group_by_fields: &mut Vec<GroupByField<'a>>,
) -> Result<(), GqlError> {
    if !field_metadata.field_type.is_composite() {
        return Err(invalid_query_input(format!(
            "Field \"{field_name}\" does not support nested subfields in groupBy"
        )));
    }

    let supported_composite_sub_fields =
        get_groupable_sub_fields_for_composite_type(&field_metadata.field_type, false);

    let keys = js_keys(definition)?;
    validate_single_key_for_group_by_or_throw(
        &keys,
        "You cannot provide multiple subfields in one GroupByInput, split them into multiple GroupByInput",
    )?;

    for sub_field_name in keys {
        if !supported_composite_sub_fields
            .as_ref()
            .is_some_and(|list| list.contains(&sub_field_name.as_str()))
        {
            return Err(invalid_query_input(format!(
                "Composite subfield \"{sub_field_name}\" is not supported in groupBy for \"{field_name}\""
            )));
        }
        if !is_true(&js_get(definition, &sub_field_name)) {
            return Err(invalid_query_input(format!(
                "Composite subfield \"{sub_field_name}\" must be set to true in groupBy for \"{field_name}\""
            )));
        }
        let mut group_by_field = GroupByField::of(field_metadata);
        group_by_field.sub_field_name = Some(sub_field_name);
        group_by_fields.push(group_by_field);
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn validate_and_transform_single_group_by_field_or_throw<'a>(
    field_names: &JsTree,
    field_name: &str,
    field_maps: &crate::filter_arg_processor::FieldMaps,
    context: &Context<'a>,
    group_by_fields: &mut Vec<GroupByField<'a>>,
) -> Result<(), GqlError> {
    let field_metadata =
        get_field_metadata_for_group_by_or_throw(field_name, field_maps, context.fields)?;

    let relation_type = relation_type_of(field_metadata)?;

    if !is_field_metadata_supported_in_group_by(
        &field_metadata.field_type,
        &field_metadata.name,
        is_system(field_metadata),
        relation_type.as_deref(),
    ) {
        return Err(invalid_query_input(format!(
            "Field \"{field_name}\" is not supported in groupBy"
        )));
    }

    let definition = js_get(field_names, field_name);
    let is_object_definition = is_plain_object(&definition);

    if is_object_definition && has_key(&definition, "unnest") {
        let error_message = format!(
            "Invalid unnest groupBy for field \"{field_name}\". Use {{\"{field_name}\": {{\"unnest\": true}}}} on ARRAY or MULTI_SELECT fields."
        );
        validate_single_key_for_group_by_or_throw(&js_keys(&definition)?, &error_message)?;
        if !is_true(&js_get(&definition, "unnest"))
            || !is_field_metadata_array_kind(&field_metadata.field_type)
        {
            return Err(invalid_query_input(error_message));
        }
        let mut group_by_field = GroupByField::of(field_metadata);
        group_by_field.should_unnest = Some(true);
        group_by_fields.push(group_by_field);
        return Ok(());
    }

    let is_group_by_relation_field = field_metadata.is_morph_or_relation()
        && is_object_definition
        && !is_group_by_date_field_definition(&definition);
    let is_group_by_relation_join_column_field = field_metadata.is_morph_or_relation()
        && is_true(&definition)
        && lookup(&field_maps.field_id_by_join_column_name, field_name).is_some();

    if is_group_by_relation_field || is_group_by_relation_join_column_field {
        // `{ ...fieldNames, [fieldName]: { id: true } }` for a join column
        let relation_definition = if is_group_by_relation_join_column_field {
            JsTree::Object(vec![("id".to_string(), JsTree::Bool(true))])
        } else {
            definition
        };
        return validate_and_transform_relation_group_by_field_or_throw(
            field_name,
            field_metadata,
            &relation_definition,
            context,
            group_by_fields,
        );
    }

    if matches!(
        field_metadata.field_type,
        FieldType::Date | FieldType::DateTime
    ) && is_group_by_date_field_definition(&definition)
    {
        let mut group_by_field = GroupByField::of(field_metadata);
        fill_date(&mut group_by_field, &definition);
        group_by_fields.push(group_by_field);
        return Ok(());
    }

    if is_true(&definition) {
        group_by_fields.push(GroupByField::of(field_metadata));
        return Ok(());
    }

    if is_object_definition {
        return validate_and_transform_composite_group_by_definition_or_throw(
            field_name,
            field_metadata,
            &definition,
            group_by_fields,
        );
    }

    Err(invalid_query_input(format!(
        "Invalid groupBy definition for field \"{field_name}\""
    )))
}

/// `validateAndTransformGroupByFieldsOrThrow`: every item of the list holds one field; the result lists the
/// resolved fields in order, at most one of them unnested.
pub fn validate_and_transform_group_by_fields_or_throw<'a>(
    group_by: &JsTree,
    flat_object_metadata: &TailObject,
    flat_object_metadata_maps: &'a HashMap<String, TailObject>,
    flat_field_metadata_maps: &'a HashMap<String, TailField>,
) -> Result<Vec<GroupByField<'a>>, GqlError> {
    let mut group_by_fields: Vec<GroupByField<'a>> = Vec::new();

    let field_maps = build_field_maps(flat_field_metadata_maps, flat_object_metadata)?;
    let context = Context {
        objects: flat_object_metadata_maps,
        fields: flat_field_metadata_maps,
    };

    let items: Vec<JsTree> = match group_by {
        JsTree::Array(items) => items.clone(),
        JsTree::String(text) => text
            .chars()
            .map(|c| JsTree::String(c.to_string()))
            .collect(),
        _ => return Err(GqlError::Type("groupBy is not iterable".to_string())),
    };

    for field_names in &items {
        let keys = js_keys(field_names)?;
        validate_single_key_for_group_by_or_throw(
            &keys,
            "You cannot provide multiple fields in one GroupByInput, split them into multiple GroupByInput",
        )?;
        for field_name in keys {
            validate_and_transform_single_group_by_field_or_throw(
                field_names,
                &field_name,
                &field_maps,
                &context,
                &mut group_by_fields,
            )?;
        }
    }

    let unnested = group_by_fields
        .iter()
        .filter(|group_by_field| group_by_field.should_unnest == Some(true))
        .count();
    if unnested > 1 {
        return Err(invalid_query_input(
            "Only one groupBy field can use unnest".to_string(),
        ));
    }

    Ok(group_by_fields)
}

/// `GroupByArgProcessorService.process`: a list is returned as it is, anything else is wrapped.
pub fn process(group_by: JsTree) -> Vec<JsTree> {
    match group_by {
        JsTree::Array(items) => items,
        other => vec![other],
    }
}

/// `GroupByArgProcessorService.getAvailableAggregations`: the aggregations of the object's fields (ids the maps
/// lack are skipped, unreadable fields left out).
pub fn get_available_aggregations(
    flat_object_metadata: &TailObject,
    flat_field_metadata_maps: &HashMap<String, TailField>,
    unreadable_field_metadata_ids: Option<&HashSet<String>>,
) -> AggregationMap {
    let object_fields: Vec<AggregationInputField> = flat_object_metadata
        .field_ids
        .iter()
        .filter_map(|id| flat_field_metadata_maps.get(id))
        .filter(|field| !unreadable_field_metadata_ids.is_some_and(|ids| ids.contains(&field.id)))
        .map(|field| AggregationInputField {
            name: field.name.clone(),
            field_type: field.field_type.clone(),
        })
        .collect();
    get_available_aggregations_from_object_fields(&object_fields)
}

/// `GroupByArgProcessorService.validateAggregateFieldKeysOrThrow`: every key must be a defined member of the
/// available aggregations (a plain object: `Object.prototype` member names count as defined).
pub fn validate_aggregate_field_keys_or_throw(
    aggregate_field_keys: &[String],
    available_aggregations: &AggregationMap,
) -> Result<(), GqlError> {
    const OBJECT_PROTOTYPE_KEYS: [&str; 12] = [
        "constructor",
        "__defineGetter__",
        "__defineSetter__",
        "hasOwnProperty",
        "__lookupGetter__",
        "__lookupSetter__",
        "isPrototypeOf",
        "propertyIsEnumerable",
        "toString",
        "valueOf",
        "__proto__",
        "toLocaleString",
    ];
    let invalid: Vec<&str> = aggregate_field_keys
        .iter()
        .map(String::as_str)
        .filter(|key| {
            available_aggregations.get(key).is_none() && !OBJECT_PROTOTYPE_KEYS.contains(key)
        })
        .collect();
    if invalid.is_empty() {
        return Ok(());
    }
    Err(invalid_query_input(format!(
        "Unknown aggregate field(s): {}",
        invalid.join(", ")
    )))
}

/// `resolveAggregateFieldKey`: the first aggregation of the operation on `field` (or `field.subField` for a numeric
/// operation on a composite), `None` for a path of more than two parts or with an empty part.
fn resolve_aggregate_field_key(
    aggregate_operation: &str,
    aggregate_field_name: &str,
    available_aggregations: &AggregationMap,
) -> Option<String> {
    let parts: Vec<&str> = aggregate_field_name.split('.').collect();
    if parts.len() > 2 || parts.iter().any(|part| part.is_empty()) {
        return None;
    }
    let parent_field = parts[0];
    let sub_field = parts.get(1);

    // `AggregateOperations[aggregateOperation]`: undefined for a key outside the enum
    let target_operation = [
        AggregateOperation::Min,
        AggregateOperation::Max,
        AggregateOperation::Avg,
        AggregateOperation::Sum,
        AggregateOperation::Count,
        AggregateOperation::CountUniqueValues,
        AggregateOperation::CountEmpty,
        AggregateOperation::CountNotEmpty,
        AggregateOperation::CountTrue,
        AggregateOperation::CountFalse,
        AggregateOperation::PercentageEmpty,
        AggregateOperation::PercentageNotEmpty,
    ]
    .into_iter()
    .find(|operation| operation.as_str() == aggregate_operation)?;

    available_aggregations
        .entries()
        .iter()
        .find(|(_, aggregation)| {
            if aggregation.aggregate_operation != target_operation {
                return false;
            }
            if aggregation.from_field != parent_field {
                return false;
            }
            match sub_field {
                Some(sub_field) => {
                    aggregation.sub_field_for_numeric_operation.as_deref() == Some(*sub_field)
                }
                None => true,
            }
        })
        .map(|(key, _)| key.clone())
}

/// `GroupByArgProcessorService.resolveToolAggregateFieldKeyOrThrow`; `aggregate_field_name` of `None` or `""` is
/// "not given".
pub fn resolve_tool_aggregate_field_key_or_throw(
    aggregate_operation: &str,
    aggregate_field_name: Option<&str>,
    available_aggregations: &AggregationMap,
) -> Result<String, GqlError> {
    let aggregate_field_name = aggregate_field_name.filter(|name| !name.is_empty());
    if aggregate_operation == "COUNT" {
        if aggregate_field_name.is_some() {
            return Err(invalid_query_input(
                "aggregateFieldName is not supported for COUNT operation".to_string(),
            ));
        }
        return Ok("totalCount".to_string());
    }

    let Some(aggregate_field_name) = aggregate_field_name else {
        return Err(invalid_query_input(format!(
            "aggregateFieldName is required for {aggregate_operation} operation"
        )));
    };

    resolve_aggregate_field_key(aggregate_operation, aggregate_field_name, available_aggregations)
        .ok_or_else(|| {
            invalid_query_input(format!(
                "No aggregation available for {aggregate_operation} on field \"{aggregate_field_name}\""
            ))
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tail_metadata::TailMetadata;
    use serde_json::json;

    /// A golden-style value as a [`JsTree`]: `{"$js": ...}` tags become `undefined` / numbers.
    fn tree_of(value: &Value) -> JsTree {
        match value {
            Value::Object(map) if map.contains_key("$js") => match map["$js"].as_str() {
                Some("undefined") => JsTree::Undefined,
                Some("NaN") => JsTree::Number(f64::NAN),
                Some("Infinity") => JsTree::Number(f64::INFINITY),
                Some("-Infinity") => JsTree::Number(f64::NEG_INFINITY),
                Some("-0") => JsTree::Number(-0.0),
                other => panic!("tag {other:?}"),
            },
            Value::Object(map) => {
                let mut entries: Vec<(String, JsTree)> =
                    map.iter().map(|(k, v)| (k.clone(), tree_of(v))).collect();
                entries.sort_by_key(|(k, _)| array_index(k).map_or((1u8, 0u32), |n| (0, n)));
                JsTree::Object(entries)
            }
            Value::Array(items) => JsTree::Array(items.iter().map(tree_of).collect()),
            other => JsTree::from(other),
        }
    }

    // ---- the spec of validate-and-transform-group-by-fields-or-throw.util.spec.ts --------------------------

    fn spec_metadata() -> TailMetadata {
        let names = [
            ("tags", "MULTI_SELECT"),
            ("aliases", "ARRAY"),
            ("name", "TEXT"),
            ("contactName", "FULL_NAME"),
            ("startedAt", "DATE_TIME"),
        ];
        let fields: Vec<Value> = names
            .iter()
            .map(|(name, field_type)| {
                json!({"id": format!("company-{name}-field-id"), "universalIdentifier": format!("company-{name}-field-universal-id"),
                       "objectMetadataId": "company-object-id", "name": name, "type": field_type, "settings": null, "isSystem": false, "morphId": null})
            })
            .collect();
        let ids: Vec<Value> = fields.iter().map(|f| f["id"].clone()).collect();
        TailMetadata::from_flat(
            &[
                json!({"id": "company-object-id", "nameSingular": "company", "namePlural": "companies", "fieldIds": ids}),
            ],
            &fields,
        )
    }

    fn run(metadata: &TailMetadata, group_by: Value) -> Result<Vec<Value>, GqlError> {
        let object = &metadata.objects["company-object-id"];
        validate_and_transform_group_by_fields_or_throw(
            &tree_of(&group_by),
            object,
            &metadata.objects,
            &metadata.fields,
        )
        .map(|fields| fields.iter().map(GroupByField::to_json).collect())
    }

    fn assert_code_and_message(error: &GqlError, needle: &str) {
        assert_eq!(error.code(), Some("INVALID_QUERY_INPUT"), "{error}");
        assert!(
            error.message().contains(needle),
            "{} !~ {needle}",
            error.message()
        );
    }

    #[test]
    fn allows_explicit_unnest_on_the_multi_value_field() {
        let metadata = spec_metadata();
        for field_name in ["tags", "aliases"] {
            let result = run(&metadata, json!([{ field_name: {"unnest": true} }])).unwrap();
            assert_eq!(result.len(), 1);
            assert_eq!(
                result[0]["fieldMetadataId"],
                json!(format!("company-{field_name}-field-id"))
            );
            assert_eq!(result[0]["shouldUnnest"], json!(true));
        }
    }

    #[test]
    fn preserves_whole_array_grouping() {
        let metadata = spec_metadata();
        for field_name in ["tags", "aliases"] {
            let result = run(&metadata, json!([{ field_name: true }])).unwrap();
            assert_eq!(
                result[0]["fieldMetadataId"],
                json!(format!("company-{field_name}-field-id"))
            );
            assert!(result[0].get("shouldUnnest").is_none());
        }
    }

    #[test]
    fn allows_one_unnested_field_alongside_a_whole_array_grouping() {
        let metadata = spec_metadata();
        let result = run(
            &metadata,
            json!([{"tags": {"unnest": true}}, {"aliases": true}]),
        )
        .unwrap();
        assert_eq!(result[0]["fieldMetadataId"], json!("company-tags-field-id"));
        assert_eq!(result[0]["shouldUnnest"], json!(true));
        assert_eq!(
            result[1]["fieldMetadataId"],
            json!("company-aliases-field-id")
        );
        assert!(result[1].get("shouldUnnest").is_none());
    }

    #[test]
    fn preserves_composite_and_date_grouping_definitions() {
        let metadata = spec_metadata();
        let result = run(
            &metadata,
            json!([{"contactName": {"firstName": true}}, {"startedAt": {"granularity": "MONTH", "timeZone": "UTC"}}]),
        )
        .unwrap();
        assert_eq!(
            result[0]["fieldMetadataId"],
            json!("company-contactName-field-id")
        );
        assert_eq!(result[0]["subFieldName"], json!("firstName"));
        assert_eq!(
            result[1]["fieldMetadataId"],
            json!("company-startedAt-field-id")
        );
        assert_eq!(result[1]["dateGranularity"], json!("MONTH"));
        assert_eq!(result[1]["timeZone"], json!("UTC"));
    }

    #[test]
    fn rejects_invalid_runtime_unnest_input() {
        let metadata = spec_metadata();
        for definition in [
            json!({"unnest": false}),
            json!({"unnest": "true"}),
            json!({"unnest": null}),
            json!({"unnest": {"$js": "undefined"}}),
            json!({"unnest": true, "extra": true}),
        ] {
            let error = run(&metadata, json!([{ "tags": definition }])).unwrap_err();
            assert_code_and_message(&error, "{\"tags\": {\"unnest\": true}}");
        }
    }

    #[test]
    fn rejects_unnest_on_the_non_array_field() {
        let metadata = spec_metadata();
        for field_name in ["name", "contactName", "startedAt"] {
            let error = run(&metadata, json!([{ field_name: {"unnest": true} }])).unwrap_err();
            assert_code_and_message(
                &error,
                &format!("{{\"{field_name}\": {{\"unnest\": true}}}}"),
            );
        }
    }

    #[test]
    fn rejects_unnest_even_when_a_date_definition_also_contains_a_granularity() {
        let metadata = spec_metadata();
        let error = run(
            &metadata,
            json!([{"startedAt": {"unnest": true, "granularity": "MONTH"}}]),
        )
        .unwrap_err();
        assert_code_and_message(&error, "{\"startedAt\": {\"unnest\": true}}");
    }

    #[test]
    fn rejects_more_than_one_unnested_grouping_entry() {
        let metadata = spec_metadata();
        for group_by in [
            json!([{"tags": {"unnest": true}}, {"aliases": {"unnest": true}}]),
            json!([{"aliases": {"unnest": true}}, {"tags": {"unnest": true}}]),
            json!([{"tags": {"unnest": true}}, {"tags": {"unnest": true}}]),
        ] {
            let error = run(&metadata, group_by).unwrap_err();
            assert_eq!(error.code(), Some("INVALID_QUERY_INPUT"));
            assert_eq!(error.message(), "Only one groupBy field can use unnest");
        }
    }

    // ---- isCompositePropertySupportedInGroupBy.test.ts (2 cases) -----------------------------------------------

    fn property(field_type: FieldType, hidden: CompositeHidden) -> CompositeProperty {
        CompositeProperty {
            name: "subField",
            field_type,
            hidden,
            is_required: false,
            is_included_in_unique_constraint: false,
            is_array: false,
            deprecation_reason: None,
            options: &[],
        }
    }

    #[test]
    fn returns_false_for_hidden_or_raw_json_composite_properties() {
        assert!(!is_composite_property_supported_in_group_by(&property(
            FieldType::Text,
            CompositeHidden::Fully
        )));
        assert!(!is_composite_property_supported_in_group_by(&property(
            FieldType::RawJson,
            CompositeHidden::NotHidden
        )));
    }

    #[test]
    fn returns_true_for_visible_non_raw_json_composite_properties() {
        assert!(is_composite_property_supported_in_group_by(&property(
            FieldType::Text,
            CompositeHidden::NotHidden
        )));
    }

    // ---- isFieldMetadataSupportedInGroupBy.test.ts (9 cases) ---------------------------------------------------

    #[test]
    fn returns_false_for_field_types_not_supported_in_group_by() {
        for (field_type, name) in [
            (FieldType::RawJson, "rawJsonField"),
            (FieldType::TsVector, "tsVectorField"),
            (FieldType::Files, "filesField"),
            (FieldType::Position, "position"),
        ] {
            assert!(!is_field_metadata_supported_in_group_by(
                &field_type,
                name,
                false,
                None
            ));
        }
    }

    #[test]
    fn returns_true_for_regular_field_types() {
        assert!(is_field_metadata_supported_in_group_by(
            &FieldType::Select,
            "stage",
            false,
            None
        ));
    }

    #[test]
    fn returns_false_for_one_to_many_relation_fields() {
        assert!(!is_field_metadata_supported_in_group_by(
            &FieldType::MorphRelation,
            "polymorphicHelperRockets",
            false,
            Some("ONE_TO_MANY")
        ));
        assert!(!is_field_metadata_supported_in_group_by(
            &FieldType::Relation,
            "opportunities",
            false,
            Some("ONE_TO_MANY")
        ));
    }

    #[test]
    fn returns_true_for_many_to_one_relation_fields() {
        assert!(is_field_metadata_supported_in_group_by(
            &FieldType::MorphRelation,
            "polymorphicOwnerRocket",
            false,
            Some("MANY_TO_ONE")
        ));
        assert!(is_field_metadata_supported_in_group_by(
            &FieldType::Relation,
            "company",
            false,
            Some("MANY_TO_ONE")
        ));
    }

    #[test]
    fn returns_false_for_internal_field_names() {
        assert!(!is_field_metadata_supported_in_group_by(
            &FieldType::Text,
            "id",
            false,
            None
        ));
        assert!(!is_field_metadata_supported_in_group_by(
            &FieldType::DateTime,
            "deletedAt",
            false,
            None
        ));
    }

    #[test]
    fn returns_false_for_system_fields() {
        assert!(!is_field_metadata_supported_in_group_by(
            &FieldType::Text,
            "customSystemField",
            true,
            None
        ));
    }

    #[test]
    fn returns_true_for_created_at_and_updated_at_even_when_system() {
        assert!(is_field_metadata_supported_in_group_by(
            &FieldType::DateTime,
            "createdAt",
            true,
            None
        ));
        assert!(is_field_metadata_supported_in_group_by(
            &FieldType::DateTime,
            "updatedAt",
            true,
            None
        ));
    }

    #[test]
    fn returns_true_for_created_by_and_updated_by_even_when_system() {
        assert!(is_field_metadata_supported_in_group_by(
            &FieldType::Actor,
            "createdBy",
            true,
            None
        ));
        assert!(is_field_metadata_supported_in_group_by(
            &FieldType::Actor,
            "updatedBy",
            true,
            None
        ));
    }

    #[test]
    fn returns_false_for_a_system_field_named_created_by_that_is_not_an_actor() {
        assert!(!is_field_metadata_supported_in_group_by(
            &FieldType::Text,
            "createdBy",
            true,
            None
        ));
    }

    // ---- own -----------------------------------------------------------------------------------------------------

    #[test]
    fn short_inputs() {
        let metadata = spec_metadata();
        assert_eq!(run(&metadata, json!([])).unwrap(), Vec::<Value>::new());
        assert_eq!(run(&metadata, json!([{}])).unwrap(), Vec::<Value>::new());
        assert_eq!(process(JsTree::Null).len(), 1);
        assert_eq!(process(JsTree::Array(vec![])).len(), 0);
        assert_eq!(
            resolve_tool_aggregate_field_key_or_throw("COUNT", None, &AggregationMap::default())
                .unwrap(),
            "totalCount"
        );
    }

    fn fixture_metadata(fixtures: &Option<Value>, name: &str) -> TailMetadata {
        let flat = &fixtures.as_ref().expect("fixtures")[name];
        TailMetadata::from_flat(
            flat["flatObjectMetadatas"]
                .as_array()
                .map_or(&[][..], Vec::as_slice),
            flat["flatFieldMetadatas"]
                .as_array()
                .map_or(&[][..], Vec::as_slice),
        )
    }

    fn aggregation_pairs(map: &AggregationMap) -> Value {
        Value::Array(
            map.entries()
                .iter()
                .map(|(key, value)| {
                    let mut object = Map::new();
                    object.insert("type".into(), json!(value.scalar.graphql_name()));
                    object.insert("description".into(), json!(value.description));
                    object.insert("fromField".into(), json!(value.from_field));
                    object.insert(
                        "fromFieldType".into(),
                        json!(value.from_field_type.as_upstream()),
                    );
                    if let Some(sub_fields) = &value.from_sub_fields {
                        object.insert("fromSubFields".into(), json!(sub_fields));
                    }
                    if let Some(sub_field) = &value.sub_field_for_numeric_operation {
                        object.insert("subFieldForNumericOperation".into(), json!(sub_field));
                    }
                    object.insert(
                        "aggregateOperation".into(),
                        json!(value.aggregate_operation.as_str()),
                    );
                    json!([key, Value::Object(object)])
                })
                .collect(),
        )
    }

    #[test]
    fn golden_group_by_args() {
        use crate::golden::{self, undefined, Outcome};

        let golden = golden::load(include_str!(
            "../../../contract/js-golden/group-by-args.json"
        ));
        let metadata_by_fixture: HashMap<String, TailMetadata> =
            ["main", "spec", "undefinedField", "nullSettings"]
                .iter()
                .map(|name| (name.to_string(), fixture_metadata(&golden.fixtures, name)))
                .collect();
        let thrown = |error: &GqlError| Outcome::Throws {
            message: error.message().to_string(),
            code: error.code().map(String::from),
            user_friendly_message: match error {
                GqlError::Port(crate::port_errors::PortError::CommonQueryRunner(e)) => {
                    Some(e.user_friendly_message().to_string())
                }
                _ => None,
            },
        };
        let field_type_of = |value: &Value| match value.as_str() {
            Some(text) => FieldType::from_upstream(text),
            None => FieldType::Unknown(format!("<not a string: {value}>")),
        };
        let text =
            |row: &golden::Row, key: &str| row.input[key].as_str().unwrap_or_default().to_string();

        let stats = golden::replay("group-by-args", &golden, |row| {
            let function = row.function.as_deref().unwrap_or_default();
            let fixture = row
                .fixture
                .as_deref()
                .and_then(|name| metadata_by_fixture.get(name));
            match function {
                "validateAndTransformGroupByFieldsOrThrow" => {
                    let metadata = fixture.expect("fixture");
                    let object = &metadata.objects[&text(row, "object")];
                    match validate_and_transform_group_by_fields_or_throw(
                        &tree_of(&row.input["groupBy"]),
                        object,
                        &metadata.objects,
                        &metadata.fields,
                    ) {
                        Ok(fields) => Outcome::Output(Value::Array(
                            fields.iter().map(GroupByField::to_json).collect(),
                        )),
                        Err(error) => thrown(&error),
                    }
                }
                "process" => {
                    let result = process(tree_of(&row.input["groupBy"]));
                    // the wrapped value or the list itself, as a list of trees
                    Outcome::Output(Value::Array(
                        result
                            .iter()
                            .map(|tree| tree_to_json(tree).unwrap_or_else(undefined))
                            .collect(),
                    ))
                }
                "getAvailableAggregations" => {
                    let metadata = fixture.expect("fixture");
                    let object = &metadata.objects[&text(row, "object")];
                    let unreadable: Option<HashSet<String>> =
                        row.input["unreadable"].as_array().map(|ids| {
                            ids.iter()
                                .filter_map(|id| id.as_str().map(String::from))
                                .collect()
                        });
                    Outcome::Output(aggregation_pairs(&get_available_aggregations(
                        object,
                        &metadata.fields,
                        unreadable.as_ref(),
                    )))
                }
                "validateAggregateFieldKeysOrThrow" => {
                    let metadata = fixture.expect("fixture");
                    let object = &metadata.objects[&text(row, "object")];
                    let available = get_available_aggregations(object, &metadata.fields, None);
                    let keys: Vec<String> = row.input["keys"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .map(|key| key.as_str().unwrap_or_default().to_string())
                        .collect();
                    match validate_aggregate_field_keys_or_throw(&keys, &available) {
                        Ok(()) => Outcome::Output(undefined()),
                        Err(error) => thrown(&error),
                    }
                }
                "resolveToolAggregateFieldKeyOrThrow" => {
                    let metadata = fixture.expect("fixture");
                    let object = &metadata.objects[&text(row, "object")];
                    let available = get_available_aggregations(object, &metadata.fields, None);
                    let name = row.input.get("name").and_then(Value::as_str);
                    match resolve_tool_aggregate_field_key_or_throw(
                        &text(row, "operation"),
                        name,
                        &available,
                    ) {
                        Ok(key) => Outcome::Output(Value::String(key)),
                        Err(error) => thrown(&error),
                    }
                }
                "isFieldMetadataSupportedInGroupBy" => {
                    Outcome::Output(json!(is_field_metadata_supported_in_group_by(
                        &field_type_of(&row.input["type"]),
                        row.input["name"].as_str().unwrap_or_default(),
                        row.input["isSystem"].as_bool().unwrap_or(false),
                        row.input["relationType"].as_str(),
                    )))
                }
                "isCompositePropertySupportedInGroupBy" => {
                    let hidden = if row.input["hidden"] == json!(true) {
                        CompositeHidden::Fully
                    } else {
                        CompositeHidden::NotHidden
                    };
                    Outcome::Output(json!(is_composite_property_supported_in_group_by(
                        &property(field_type_of(&row.input["type"]), hidden)
                    )))
                }
                "getGroupableSubFieldsForCompositeType" => {
                    let exclude = row.input["options"]["excludeDeprecated"] == json!(true);
                    match get_groupable_sub_fields_for_composite_type(
                        &field_type_of(&row.input["type"]),
                        exclude,
                    ) {
                        Some(list) => Outcome::Output(json!(list)),
                        None => Outcome::Output(json!(null)),
                    }
                }
                "isGroupByDateFieldDefinition" => Outcome::Output(json!(
                    is_group_by_date_field_definition(&tree_of(&row.input["value"]))
                )),
                "isRelationNestedFieldSupportedInGroupBy" => {
                    let flat = [golden::clean(&row.input["field"]).unwrap().unwrap()];
                    let field_metadata = TailMetadata::from_flat(&[], &flat);
                    let field = field_metadata.fields.values().next().expect("one field");
                    match is_relation_nested_field_supported_in_group_by(
                        &text(row, "nestedFieldName"),
                        field,
                    ) {
                        Ok(supported) => Outcome::Output(json!(supported)),
                        Err(error) => thrown(&error),
                    }
                }
                "isFieldMetadataArrayKind" => Outcome::Output(json!(is_field_metadata_array_kind(
                    &field_type_of(&row.input["type"])
                ))),
                other => Outcome::Unsupported(format!("function {other}")),
            }
        });
        assert_eq!(stats.replayed, 9339, "every row replayed ({stats:?})");
        assert_eq!(stats.not_expressible + stats.optional_skipped, 0);
    }
}
