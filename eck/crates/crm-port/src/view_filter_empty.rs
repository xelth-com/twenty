//! Q-055, part 2: the shapes a view filter is made of and the emptiness helpers.
//!
//! Ports (under `packages/twenty-shared/src/utils/`):
//!
//! - `filter/turnRecordFilterIntoGqlOperationFilter.ts` type `FieldShared` -> [`FieldShared`];
//!   `filter/turnRecordFilterGroupIntoGqlOperationFilter.ts` types `RecordFilter`, `RecordFilterGroup` ->
//!   [`RecordFilter`], [`RecordFilterGroup`]; `types/RecordFilterValueDependencies.ts` ->
//!   [`RecordFilterValueDependencies`]
//! - `filter/isRecordFilterOperandExpectingValue.ts` -> [`is_record_filter_operand_expecting_value`]
//! - `filter/isRecordFilterValueValid.ts` -> [`is_record_filter_value_valid`]
//! - `filter/isEmptinessOperand.ts` + `filter/checkIfShouldComputeEmptinessFilter.ts` ->
//!   [`check_if_should_compute_emptiness_filter`]
//! - `filter/utils/getFilterTypeFromFieldType.ts` -> [`get_filter_type_from_field_type`]
//! - `filter/utils/generateILikeFiltersForCompositeFields.ts` -> [`generate_ilike_filters_for_composite_fields`]
//! - `filter/computeEmptyGqlOperationFilterForEmails.ts`, `...ForLinks.ts`, `...ForMorphRelation.ts` ->
//!   [`compute_empty_gql_operation_filter_for_emails`], [`compute_empty_gql_operation_filter_for_links`],
//!   [`compute_empty_gql_operation_filter_for_morph_relation`]
//! - `filter/computeMorphRelationJoinColumnNames.ts`, `fieldMetadata/compute-morph-relation-gql-field-name.ts`,
//!   `fieldMetadata/compute-relation-gql-field-join-column-name.ts`, `strings/capitalize.ts` ->
//!   [`compute_morph_relation_join_column_names`], [`compute_morph_relation_gql_field_name`]
//! - `filter/utils/getEmptyRecordGqlOperationFilter.ts` -> [`get_empty_record_gql_operation_filter`]
//!
//! The metadata view is this module's own (`FieldShared` is exactly what upstream's functions read: id, name, type,
//! label, `relation.sourceObjectMetadata.id`, `morphRelations`); the field type is kept as upstream's string so
//! every `FieldMetadataType` (and an unknown one) falls through `getFilterTypeFromFieldType` as upstream does.

use crate::tail_support::{Nullish, ViewFilterOperand};
use crate::view_filter_schemas::{is_js_whitespace, js_trim, ViewFilterError};
use serde_json::{json, Map, Value};

// ---------------------------------------------------------------------------------------------------------------
// shapes
// ---------------------------------------------------------------------------------------------------------------

/// `FieldSharedMorphRelation`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MorphRelation {
    /// `RelationType` (`MANY_TO_ONE`, `ONE_TO_MANY`; anything else is rejected where a name is computed).
    pub relation_type: String,
    pub target_object_metadata_id: String,
    pub target_name_singular: String,
    pub target_name_plural: String,
}

/// `FieldShared`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FieldShared {
    pub id: String,
    pub name: String,
    /// `FieldMetadataType` as upstream's string (`TEXT`, `MORPH_RELATION`, ...).
    pub field_type: String,
    pub label: String,
    /// `relation?.sourceObjectMetadata.id` (`None` for an absent or null `relation`).
    pub relation_source_object_metadata_id: Option<String>,
    /// `morphRelations` (`None` for absent or null).
    pub morph_relations: Option<Vec<MorphRelation>>,
}

/// A JSON property that is present and not the golden files' tagged `undefined`.
fn prop<'a>(object: &'a Value, key: &str) -> Option<&'a Value> {
    object
        .get(key)
        .filter(|v| v.get("$js").and_then(|t| t.as_str()) != Some("undefined"))
}

fn text(object: &Value, key: &str) -> String {
    prop(object, key)
        .and_then(|v| v.as_str())
        .unwrap_or_default()
        .to_string()
}

/// A nullish string property: absent = `Undefined`, `null` = `Null`.
fn nullish_text(object: &Value, key: &str) -> Nullish<String> {
    match prop(object, key) {
        None => Nullish::Undefined,
        Some(Value::Null) => Nullish::Null,
        Some(v) => Nullish::Value(v.as_str().unwrap_or_default().to_string()),
    }
}

impl FieldShared {
    /// From the JSON upstream passes (`{id, name, type, label, relation?, morphRelations?}`).
    pub fn from_json(value: &Value) -> FieldShared {
        let morph_relations = match prop(value, "morphRelations") {
            Some(Value::Array(items)) => Some(
                items
                    .iter()
                    .map(|m| {
                        let target = prop(m, "targetObjectMetadata")
                            .cloned()
                            .unwrap_or(Value::Null);
                        MorphRelation {
                            relation_type: text(m, "type"),
                            target_object_metadata_id: text(&target, "id"),
                            target_name_singular: text(&target, "nameSingular"),
                            target_name_plural: text(&target, "namePlural"),
                        }
                    })
                    .collect(),
            ),
            _ => None,
        };
        FieldShared {
            id: text(value, "id"),
            name: text(value, "name"),
            field_type: text(value, "type"),
            label: text(value, "label"),
            relation_source_object_metadata_id: prop(value, "relation")
                .and_then(|r| prop(r, "sourceObjectMetadata"))
                .and_then(|s| prop(s, "id"))
                .and_then(|i| i.as_str())
                .map(|s| s.to_string()),
            morph_relations,
        }
    }
}

/// `RecordFilter` (without `id`, which nothing reads).
#[derive(Debug, Clone, PartialEq)]
pub struct RecordFilter {
    pub field_metadata_id: String,
    /// Typed `string` upstream, but an operand that expects no value lets `undefined` / `null` through.
    pub value: Nullish<String>,
    pub operand: ViewFilterOperand,
    pub sub_field_name: Nullish<String>,
    pub relation_target_field_metadata_id: Nullish<String>,
    pub record_filter_group_id: Nullish<String>,
    /// Carried, never read by the conversion (filters keep their array order).
    pub position_in_record_filter_group: Option<f64>,
}

impl RecordFilter {
    /// From upstream's JSON. `None` when the operand is not a `ViewFilterOperand`.
    pub fn from_json(value: &Value) -> Option<RecordFilter> {
        Some(RecordFilter {
            field_metadata_id: text(value, "fieldMetadataId"),
            value: nullish_text(value, "value"),
            operand: ViewFilterOperand::parse(prop(value, "operand")?.as_str()?)?,
            sub_field_name: nullish_text(value, "subFieldName"),
            relation_target_field_metadata_id: nullish_text(value, "relationTargetFieldMetadataId"),
            record_filter_group_id: nullish_text(value, "recordFilterGroupId"),
            position_in_record_filter_group: prop(value, "positionInRecordFilterGroup")
                .and_then(|v| v.as_f64()),
        })
    }

    /// `` `${recordFilter.value}` `` (a template literal: `undefined` / `null` print as words).
    pub(crate) fn value_text(&self) -> String {
        nullish_template(&self.value)
    }

    /// The value where upstream calls a string method on it: a `TypeError` for `undefined` / `null`, worded as V8
    /// words it (`Cannot read properties of undefined (reading 'trim')`).
    pub(crate) fn value_for_method(&self, method: &str) -> Result<&str, ViewFilterError> {
        match &self.value {
            Nullish::Value(v) => Ok(v),
            Nullish::Undefined => Err(read_property_error("undefined", method)),
            Nullish::Null => Err(read_property_error("null", method)),
        }
    }

    /// The value as a schema input (`string | null | undefined`).
    pub(crate) fn schema_input(&self) -> Option<Option<&str>> {
        match &self.value {
            Nullish::Undefined => None,
            Nullish::Null => Some(None),
            Nullish::Value(v) => Some(Some(v.as_str())),
        }
    }

    /// `isNonEmptyString(recordFilter.subFieldName)` (@sniptt/guards `build/guards/convenience.js` lines 14-16:
    /// a string of length > 0).
    pub(crate) fn sub_field(&self) -> Option<&str> {
        match &self.sub_field_name {
            Nullish::Value(s) if !s.is_empty() => Some(s),
            _ => None,
        }
    }
}

pub(crate) fn read_property_error(of: &str, property: &str) -> ViewFilterError {
    ViewFilterError::Type(format!(
        "Cannot read properties of {} (reading '{}')",
        of, property
    ))
}

/// A nullish string interpolated into a template literal.
pub(crate) fn nullish_template(value: &Nullish<String>) -> String {
    match value {
        Nullish::Undefined => "undefined".into(),
        Nullish::Null => "null".into(),
        Nullish::Value(v) => v.clone(),
    }
}

/// `RecordFilterGroup`.
#[derive(Debug, Clone, PartialEq)]
pub struct RecordFilterGroup {
    pub id: String,
    pub parent_record_filter_group_id: Nullish<String>,
    /// `RecordFilterGroupLogicalOperator` (`AND` / `OR`; anything else throws when the group is converted).
    pub logical_operator: String,
    pub position_in_record_filter_group: Option<f64>,
}

impl RecordFilterGroup {
    pub fn from_json(value: &Value) -> RecordFilterGroup {
        RecordFilterGroup {
            id: text(value, "id"),
            parent_record_filter_group_id: nullish_text(value, "parentRecordFilterGroupId"),
            logical_operator: text(value, "logicalOperator"),
            position_in_record_filter_group: prop(value, "positionInRecordFilterGroup")
                .and_then(|v| v.as_f64()),
        }
    }
}

/// `RecordFilterValueDependencies`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RecordFilterValueDependencies {
    pub current_workspace_member_id: Option<String>,
    /// `currentRecord?.id`.
    pub current_record_id: Option<String>,
    /// `timeZone` (an IANA name or an offset; `None` = the system zone where upstream reads `Temporal.Now`).
    pub time_zone: Option<String>,
}

impl RecordFilterValueDependencies {
    pub fn from_json(value: &Value) -> RecordFilterValueDependencies {
        let opt = |v: Option<&Value>| v.and_then(|x| x.as_str()).map(|s| s.to_string());
        RecordFilterValueDependencies {
            current_workspace_member_id: opt(prop(value, "currentWorkspaceMemberId")),
            current_record_id: opt(prop(value, "currentRecord").and_then(|r| prop(r, "id"))),
            time_zone: opt(prop(value, "timeZone")),
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------
// small predicates
// ---------------------------------------------------------------------------------------------------------------

/// `isRecordFilterOperandExpectingValue(operand)`.
pub fn is_record_filter_operand_expecting_value(operand: ViewFilterOperand) -> bool {
    !matches!(
        operand,
        ViewFilterOperand::IsNotNull
            | ViewFilterOperand::IsEmpty
            | ViewFilterOperand::IsNotEmpty
            | ViewFilterOperand::IsInPast
            | ViewFilterOperand::IsInFuture
            | ViewFilterOperand::IsToday
    )
}

/// `isRecordFilterValueValid({operand, value})`: `isDefined(value) && value !== '' && value !== '[]'` for an operand
/// that expects a value (isDefined: `packages/twenty-shared/src/utils/validation/isDefined.ts`, not null and not
/// undefined).
pub fn is_record_filter_value_valid(operand: ViewFilterOperand, value: &Nullish<String>) -> bool {
    if !is_record_filter_operand_expecting_value(operand) {
        return true;
    }
    match value {
        Nullish::Value(v) => !v.is_empty() && v != "[]",
        _ => false,
    }
}

/// `getFilterTypeFromFieldType(fieldType)`: `RELATION` and `MORPH_RELATION` share `RELATION`, every type not listed
/// (TEXT, RICH_TEXT, POSITION, an unknown string, ...) is `TEXT`.
pub fn get_filter_type_from_field_type(field_type: &str) -> &'static str {
    match field_type {
        "DATE_TIME" => "DATE_TIME",
        "DATE" => "DATE",
        "LINKS" => "LINKS",
        "FULL_NAME" => "FULL_NAME",
        "NUMBER" => "NUMBER",
        "CURRENCY" => "CURRENCY",
        "EMAILS" => "EMAILS",
        "PHONES" => "PHONES",
        "RELATION" | "MORPH_RELATION" => "RELATION",
        "SELECT" => "SELECT",
        "MULTI_SELECT" => "MULTI_SELECT",
        "ADDRESS" => "ADDRESS",
        "RATING" => "RATING",
        "ACTOR" => "ACTOR",
        "ARRAY" => "ARRAY",
        "RAW_JSON" => "RAW_JSON",
        "FILES" => "FILES",
        "BOOLEAN" => "BOOLEAN",
        "TS_VECTOR" => "TS_VECTOR",
        "UUID" => "UUID",
        _ => "TEXT",
    }
}

/// `checkIfShouldComputeEmptinessFilter`: an emptiness operand (`IS_EMPTY` / `IS_NOT_EMPTY`, isEmptinessOperand.ts)
/// on a filter type other than `BOOLEAN` and `TS_VECTOR`.
pub fn check_if_should_compute_emptiness_filter(
    operand: ViewFilterOperand,
    field_type: &str,
) -> bool {
    if !matches!(
        operand,
        ViewFilterOperand::IsEmpty | ViewFilterOperand::IsNotEmpty
    ) {
        return false;
    }
    !matches!(
        get_filter_type_from_field_type(field_type),
        "BOOLEAN" | "TS_VECTOR"
    )
}

// ---------------------------------------------------------------------------------------------------------------
// JSON builders
// ---------------------------------------------------------------------------------------------------------------

/// `{ [key]: value }`.
pub(crate) fn obj(key: &str, value: Value) -> Value {
    let mut map = Map::new();
    map.insert(key.to_string(), value);
    Value::Object(map)
}

/// `{ [field]: { [sub]: value } }`.
pub(crate) fn sub(field: &str, sub_field: &str, value: Value) -> Value {
    obj(field, obj(sub_field, value))
}

pub(crate) fn is_null() -> Value {
    json!({ "is": "NULL" })
}

pub(crate) fn ilike(text: &str) -> Value {
    json!({ "ilike": format!("%{}%", text) })
}

pub(crate) fn like(text: &str) -> Value {
    json!({ "like": format!("%{}%", text) })
}

// ---------------------------------------------------------------------------------------------------------------
// composite ILIKE, morph names
// ---------------------------------------------------------------------------------------------------------------

/// `generateILikeFiltersForCompositeFields(filterString, baseFieldName, subFields, emptyCheck)`. The tokens are
/// `filterString.trim().split(/\s+/).filter(Boolean)` (JS `\s` = [`is_js_whitespace`]).
pub fn generate_ilike_filters_for_composite_fields(
    filter_string: &str,
    base_field_name: &str,
    sub_fields: &[&str],
    empty_check: bool,
) -> Vec<Value> {
    if empty_check {
        return sub_fields
            .iter()
            .map(|s| {
                json!({ "or": [
                    sub(base_field_name, s, is_null()),
                    sub(base_field_name, s, json!({ "ilike": "" })),
                ]})
            })
            .collect();
    }
    let tokens: Vec<&str> = js_trim(filter_string)
        .split(is_js_whitespace)
        .filter(|t| !t.is_empty())
        .collect();
    if tokens.len() <= 1 {
        let token = tokens.first().copied().unwrap_or("");
        return sub_fields
            .iter()
            .map(|s| sub(base_field_name, s, ilike(token)))
            .collect();
    }
    vec![json!({ "and": tokens
        .iter()
        .map(|t| json!({ "or": sub_fields
            .iter()
            .map(|s| sub(base_field_name, s, ilike(t)))
            .collect::<Vec<_>>() }))
        .collect::<Vec<_>>() })]
}

/// `capitalize(text)` (strings/capitalize.ts): `charAt(0).toUpperCase() + slice(1)`. `charAt(0)` is one UTF-16
/// code unit, so a first character outside the BMP (a lone high surrogate there) is left as it is.
fn capitalize(text: &str) -> String {
    let mut chars = text.chars();
    match chars.next() {
        None => String::new(),
        Some(first) if (first as u32) > 0xFFFF => text.to_string(),
        Some(first) => {
            let mut out: String = first.to_uppercase().collect();
            out.push_str(chars.as_str());
            out
        }
    }
}

/// `computeMorphRelationGqlFieldName({fieldName, relationType, targetObjectMetadataNameSingular, ...Plural})`.
pub fn compute_morph_relation_gql_field_name(
    field_name: &str,
    morph_relation: &MorphRelation,
) -> Result<String, ViewFilterError> {
    match morph_relation.relation_type.as_str() {
        "MANY_TO_ONE" => Ok(format!(
            "{}{}",
            field_name,
            capitalize(&morph_relation.target_name_singular)
        )),
        "ONE_TO_MANY" => Ok(format!(
            "{}{}",
            field_name,
            capitalize(&morph_relation.target_name_plural)
        )),
        other => Err(ViewFilterError::custom(
            format!(
                "Invalid relation type ({}) for field {} on {}",
                other, field_name, morph_relation.target_name_singular
            ),
            "INVALID_RELATION_TYPE_FOR_COMPUTE_MORPH_RELATION_GQL_FIELD_NAME",
        )),
    }
}

/// `computeMorphRelationJoinColumnNames({fieldMetadataItem})`: one `<gqlFieldName>Id` per morph relation.
pub fn compute_morph_relation_join_column_names(
    field_name: &str,
    morph_relations: Option<&[MorphRelation]>,
) -> Result<Vec<String>, ViewFilterError> {
    morph_relations
        .unwrap_or(&[])
        .iter()
        .map(|m| compute_morph_relation_gql_field_name(field_name, m).map(|n| format!("{}Id", n)))
        .collect()
}

/// `isNonEmptyArray(morphRelations)` (array/isNonEmptyArray.ts).
pub(crate) fn non_empty_morph_relations(field: &FieldShared) -> Option<&[MorphRelation]> {
    match &field.morph_relations {
        Some(items) if !items.is_empty() => Some(items),
        _ => None,
    }
}

// ---------------------------------------------------------------------------------------------------------------
// emptiness
// ---------------------------------------------------------------------------------------------------------------

fn unknown_subfield_name(sub_field_name: &str) -> ViewFilterError {
    ViewFilterError::custom(
        format!("Unknown subfield name {}", sub_field_name),
        "UNKNOWN_SUBFIELD_NAME",
    )
}

fn empty_pair(field: &str, sub_field: &str, empty: Value) -> Value {
    json!({ "or": [sub(field, sub_field, empty), sub(field, sub_field, is_null())] })
}

fn empty_list(field: &str, sub_field: &str) -> Value {
    json!({ "or": [sub(field, sub_field, is_null()), sub(field, sub_field, json!({ "like": "[]" }))] })
}

/// `computeEmptyGqlOperationFilterForEmails({recordFilter, correspondingFieldMetadataItem})`.
pub fn compute_empty_gql_operation_filter_for_emails(
    record_filter: &RecordFilter,
    field_name: &str,
) -> Result<Value, ViewFilterError> {
    let primary = empty_pair(field_name, "primaryEmail", json!({ "eq": "" }));
    let additional = empty_list(field_name, "additionalEmails");
    match record_filter.sub_field() {
        Some("primaryEmail") => Ok(primary),
        Some("additionalEmails") => Ok(additional),
        Some(other) => Err(unknown_subfield_name(other)),
        None => Ok(json!({ "and": [primary, additional] })),
    }
}

/// `computeEmptyGqlOperationFilterForLinks({recordFilter, correspondingFieldMetadataItem})`.
pub fn compute_empty_gql_operation_filter_for_links(
    record_filter: &RecordFilter,
    field_name: &str,
) -> Result<Value, ViewFilterError> {
    let label = empty_pair(field_name, "primaryLinkLabel", json!({ "eq": "" }));
    let url = empty_pair(field_name, "primaryLinkUrl", json!({ "eq": "" }));
    let secondary = empty_list(field_name, "secondaryLinks");
    match record_filter.sub_field() {
        Some("primaryLinkLabel") => Ok(label),
        Some("primaryLinkUrl") => Ok(url),
        Some("secondaryLinks") => Ok(secondary),
        Some(other) => Err(unknown_subfield_name(other)),
        None => Ok(json!({ "and": [label, url, secondary] })),
    }
}

/// `computeEmptyGqlOperationFilterForMorphRelation({correspondingFieldMetadataItem})`.
pub fn compute_empty_gql_operation_filter_for_morph_relation(
    field: &FieldShared,
) -> Result<Value, ViewFilterError> {
    match non_empty_morph_relations(field) {
        None => Ok(obj(&format!("{}Id", field.name), is_null())),
        Some(relations) => Ok(
            json!({ "and": compute_morph_relation_join_column_names(&field.name, Some(relations))?
            .iter()
            .map(|c| obj(c, is_null()))
            .collect::<Vec<_>>() }),
        ),
    }
}

const ADDRESS_SUB_FIELDS: [&str; 6] = [
    "addressStreet1",
    "addressStreet2",
    "addressCity",
    "addressState",
    "addressCountry",
    "addressPostcode",
];

/// `getEmptyRecordGqlOperationFilter({operand, correspondingField, recordFilter})`.
pub fn get_empty_record_gql_operation_filter(
    operand: ViewFilterOperand,
    field: &FieldShared,
    record_filter: &RecordFilter,
) -> Result<Value, ViewFilterError> {
    let name = field.name.as_str();
    let composite = record_filter.sub_field();
    let filter_type = get_filter_type_from_field_type(&field.field_type);
    let empty = match filter_type {
        "TEXT" => json!({ "or": [obj(name, json!({ "ilike": "" })), obj(name, is_null())] }),
        "PHONES" => match composite {
            None => json!({ "and": [
                { "or": [sub(name, "primaryPhoneNumber", is_null()), sub(name, "primaryPhoneNumber", json!({ "ilike": "" }))] },
                { "or": [sub(name, "additionalPhones", is_null()), sub(name, "additionalPhones", json!({ "like": "[]" }))] },
            ]}),
            Some(c @ ("primaryPhoneNumber" | "primaryPhoneCallingCode")) => {
                json!({ "or": [sub(name, c, is_null()), sub(name, c, json!({ "ilike": "" }))] })
            }
            Some("additionalPhones") => json!({ "or": [
                sub(name, "additionalPhones", is_null()),
                sub(name, "additionalPhones", json!({ "like": "[]" })),
            ]}),
            Some(other) => {
                return Err(ViewFilterError::Error(format!(
                    "Unsupported composite field name {} for filter type {}",
                    other, filter_type
                )))
            }
        },
        "CURRENCY" => {
            // compositeFieldName === 'currencyCode' (strict equality on the raw sub-field name)
            let code =
                matches!(&record_filter.sub_field_name, Nullish::Value(s) if s == "currencyCode");
            let key = if code { "currencyCode" } else { "amountMicros" };
            json!({ "or": [sub(name, key, is_null())] })
        }
        "FULL_NAME" => match composite {
            None => {
                json!({ "and": generate_ilike_filters_for_composite_fields("", name, &["firstName", "lastName"], true) })
            }
            Some(c) => empty_pair(name, c, json!({ "ilike": "" })),
        },
        "LINKS" => compute_empty_gql_operation_filter_for_links(record_filter, name)?,
        "ADDRESS" => match composite {
            None => json!({ "and": ADDRESS_SUB_FIELDS
                .iter()
                .map(|s| empty_pair(name, s, json!({ "ilike": "" })))
                .collect::<Vec<_>>() }),
            Some(c) => empty_pair(name, c, json!({ "ilike": "" })),
        },
        "NUMBER" | "RATING" | "DATE" | "DATE_TIME" | "SELECT" | "UUID" => obj(name, is_null()),
        "MULTI_SELECT" | "ARRAY" => {
            json!({ "or": [obj(name, is_null()), obj(name, json!({ "isEmptyArray": true }))] })
        }
        "RELATION" => {
            if field.field_type == "MORPH_RELATION" {
                compute_empty_gql_operation_filter_for_morph_relation(field)?
            } else {
                obj(&format!("{}Id", name), is_null())
            }
        }
        "ACTOR" if composite == Some("workspaceMemberId") => {
            sub(name, "workspaceMemberId", is_null())
        }
        "ACTOR" => {
            json!({ "or": [sub(name, "name", json!({ "ilike": "" })), sub(name, "name", is_null())] })
        }
        "FILES" | "RAW_JSON" => json!({ "or": [obj(name, is_null())] }),
        "EMAILS" => compute_empty_gql_operation_filter_for_emails(record_filter, name)?,
        other => {
            return Err(ViewFilterError::custom(
                format!("Unsupported empty filter type {}", other),
                "UNSUPPORTED_EMPTY_FILTER_TYPE",
            ))
        }
    };
    match operand {
        ViewFilterOperand::IsEmpty => Ok(empty),
        ViewFilterOperand::IsNotEmpty => Ok(json!({ "not": empty })),
        other => Err(ViewFilterError::custom(
            format!(
                "Unknown operand {} for {} filter",
                other.as_str(),
                filter_type
            ),
            "UNKNOWN_OPERAND_FOR_FILTER",
        )),
    }
}
