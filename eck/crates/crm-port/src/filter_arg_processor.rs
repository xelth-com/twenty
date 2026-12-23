//! Q-035 `filter_arg_processor`: validation and normalisation of a `filter` argument against the object's metadata.
//!
//! Ports (all under `packages/twenty-server/src/engine/api/common/common-args-processors/filter-arg-processor/`):
//!
//! - `filter-arg-processor.service.ts` (`FilterArgProcessorService.process` and its private methods) ->
//!   [`process_filter`]
//! - `utils/validate-and-transform-operator-and-value.util.ts` -> [`validate_and_transform_operator_and_value`]
//! - `utils/validate-and-transform-value-or-throw.util.ts` -> [`validate_and_transform_value_or_throw`]
//! - `utils/validate-and-transform-value-by-field-type.util.ts` -> [`validate_and_transform_value_by_field_type`]
//! - `utils/validate-and-transform-array-items.util.ts` -> [`validate_and_transform_array_items`]
//! - `utils/validate-field-reference-filter-value-or-throw.util.ts` ->
//!   [`validate_field_reference_filter_value_or_throw`]
//! - `constants/max-relation-filter-depth.constant.ts` -> [`MAX_RELATION_FILTER_DEPTH`]
//! - `twenty-shared/src/workflow/utils/parseBooleanFromStringValue.ts` -> [`parse_boolean_from_string_value`]
//!   (`=== 'true'` / `=== 'false'` only)
//! - metadata helpers read on the way: `buildFieldMapsFromFlatObjectMetadata` (with
//!   `getFlatFieldsFromFlatObjectMetadata`: missing ids skipped, morph heads dropped),
//!   `findFlatFieldMetadataByName`, `findFlatEntityByIdInFlatEntityMaps`, `computeMorphOrRelationFieldJoinColumnName`
//!   (`<name>Id`).
//!
//! The four filter-side validators (`validator-utils/*.ts`) are the data-side ones of Q-019 / Q-021 with the code
//! INVALID_ARGS_FILTER: [`crate::validate_simple_fields`] takes the code as a parameter; the filter date validator
//! is [`crate::validate_date_fields::validate_date_time_field_for_filter_or_throw`], the filter DATE validator is the
//! data-side one with its code replaced (message and friendly text are identical in both files).
//!
//! JS behaviour that leaks in (all pinned by `filter-arg-processor.json`, rows produced by the real code):
//! - `Object.entries(x)`: an object (own keys), an array (`'0'`, `'1'`, ...), a string (one entry per UTF-16 unit),
//!   a number or boolean (no entries) - null throws `TypeError: Cannot convert undefined or null to object`.
//! - `value.map(...)` on a non-array `and` / `or` value: `TypeError: value.map is not a function`
//!   (`Cannot read properties of null (reading 'map')` for null).
//! - `field.settings.relationType` in `buildFieldMapsFromFlatObjectMetadata` is read WITHOUT optional chaining: a
//!   relation field with no `settings` makes every call over its object throw
//!   `TypeError: Cannot read properties of undefined (reading 'relationType')`.
//! - `fieldIdByName` / `fieldIdByJoinColumnName` are plain objects: a key that is a member of `Object.prototype`
//!   (`constructor`, `toString`, ...) and not an own key answers a function, which `isDefined` accepts. The effect is
//!   modelled by [`MapEntry::Prototype`] (see [`lookup`]).
//! - `getOperatorsForFieldType` ends in `assertUnreachable`, which throws `Error("Didn't expect to get here.")` for a
//!   type outside the enum: [`DIDNT_EXPECT_TO_GET_HERE`].
//!
//! Input classes NOT covered: `undefined` / `NaN` / `Infinity` nested inside a filter (not JSON, and not producible by
//! GraphQL or REST input); a field whose name is `__proto__` (a plain-object assignment changes the prototype
//! upstream); a string filter holding a lone surrogate.

use crate::composite_type_definitions::composite_type_definition;
use crate::filter_operators::{
    get_operators_for_field_type, is_field_reference_filter_operator,
    parse_field_reference_filter_value, parse_number_value, validate_array_operator_value_or_throw,
    validate_is_empty_array_operator_value_or_throw, validate_is_operator_filter_value_or_throw,
    validate_string_operator_value_or_throw,
};
use crate::graphql_ast_helpers::GqlError;
use crate::js::{js_order_own_keys, JsValue};
use crate::port_errors::{
    CommonQueryRunnerException, CommonQueryRunnerExceptionCode, PortError, STANDARD_ERROR_MESSAGE,
};
use crate::tail_metadata::{TailField, TailMetadata, TailObject};
use crate::validate_date_fields::{
    validate_date_field_or_throw, validate_date_time_field_for_filter_or_throw, DateValue,
};
use crate::validate_simple_fields::{
    validate_boolean_field_or_throw, validate_number_field_or_throw, validate_uuid_field_or_throw,
};
use crm_core::metadata::FieldType;
use serde_json::{Map, Value};
use std::collections::HashMap;

/// `MAX_RELATION_FILTER_DEPTH`.
pub const MAX_RELATION_FILTER_DEPTH: usize = 1;

/// The message of `assertUnreachable` (twenty-shared), thrown by `getOperatorsForFieldType` for an unknown type.
pub const DIDNT_EXPECT_TO_GET_HERE: &str = "Didn't expect to get here.";

const FILTER: CommonQueryRunnerExceptionCode = CommonQueryRunnerExceptionCode::InvalidArgsFilter;
pub(crate) const FILTER_RANGE_HINT: &str = "For a range, put each bound in its own condition: and: [{ <field>: { gte: ... } }, { <field>: { lt: ... } }].";

impl From<CommonQueryRunnerException> for GqlError {
    fn from(error: CommonQueryRunnerException) -> Self {
        GqlError::Port(PortError::CommonQueryRunner(error))
    }
}

fn exception(message: String, friendly: String) -> GqlError {
    CommonQueryRunnerException::new(message, FILTER, friendly).into()
}

/// What a filter util returns where upstream returns `unknown`: `undefined`, a number (NaN and the infinities pass
/// through a TEXT field untouched) or a JSON value.
#[derive(Debug, Clone, PartialEq)]
pub enum JsOut {
    Undefined,
    Number(f64),
    Json(Value),
}

impl JsOut {
    fn of(value: JsValue<'_>) -> JsOut {
        match value {
            JsValue::Undefined => JsOut::Undefined,
            JsValue::Number(number) => JsOut::Number(number),
            other => JsOut::Json(other.to_json()),
        }
    }

    /// The JSON value (`undefined` becomes null: it cannot occur nested in a JSON filter).
    pub fn into_value(self) -> Value {
        match self {
            JsOut::Undefined => Value::Null,
            JsOut::Number(number) => JsValue::Number(number).to_json(),
            JsOut::Json(value) => value,
        }
    }
}

/// `parseBooleanFromStringValue` (parseBooleanFromStringValue.ts): `'true'` and `'false'` become booleans, any other
/// value is returned as it is.
pub fn parse_boolean_from_string_value(value: JsValue<'_>) -> JsValue<'_> {
    match value {
        JsValue::String("true") => JsValue::Bool(true),
        JsValue::String("false") => JsValue::Bool(false),
        other => other,
    }
}

/// `validateAndTransformValueByFieldType`.
pub fn validate_and_transform_value_by_field_type<'a>(
    value: JsValue<'a>,
    field_type: &FieldType,
    field_name: &str,
) -> Result<JsValue<'a>, GqlError> {
    match field_type {
        FieldType::Number | FieldType::Numeric | FieldType::Position => {
            let coerced_number = parse_number_value(value, field_type);
            validate_number_field_or_throw(coerced_number, field_name, FILTER)?;
            Ok(coerced_number)
        }
        FieldType::Boolean => {
            let coerced_boolean = if matches!(value, JsValue::String(_)) {
                parse_boolean_from_string_value(value)
            } else {
                value
            };
            validate_boolean_field_or_throw(coerced_boolean, field_name, FILTER)?;
            Ok(coerced_boolean)
        }
        FieldType::Uuid | FieldType::Relation | FieldType::MorphRelation => {
            validate_uuid_field_or_throw(value, field_name, FILTER)?;
            Ok(value)
        }
        FieldType::Date => {
            // same message and friendly text as the filter-side file; only the code differs from the data side
            validate_date_field_or_throw(DateValue::Js(value), field_name).map_err(|error| {
                CommonQueryRunnerException::new(error.message, FILTER, error.user_friendly_message)
            })?;
            Ok(value)
        }
        FieldType::DateTime => {
            validate_date_time_field_for_filter_or_throw(DateValue::Js(value), field_name)?;
            Ok(value)
        }
        _ => Ok(value),
    }
}

/// `validateAndTransformArrayItems`: a `null` item stays, every other item goes through
/// [`validate_and_transform_value_by_field_type`].
pub fn validate_and_transform_array_items(
    values: &[Value],
    field_type: &FieldType,
    field_name: &str,
) -> Result<Vec<Value>, GqlError> {
    values
        .iter()
        .map(|item| {
            if item.is_null() {
                return Ok(item.clone());
            }
            validate_and_transform_value_by_field_type(JsValue::from(item), field_type, field_name)
                .map(|value| JsOut::of(value).into_value())
        })
        .collect()
}

/// `validateAndTransformValueOrThrow`.
pub fn validate_and_transform_value_or_throw(
    operator: &str,
    value: JsValue<'_>,
    field_type: &FieldType,
    field_name: &str,
) -> Result<JsOut, GqlError> {
    match operator {
        "is" => {
            validate_is_operator_filter_value_or_throw(value)?;
            Ok(JsOut::of(value))
        }
        "isEmptyArray" => {
            validate_is_empty_array_operator_value_or_throw(value, field_name)?;
            Ok(JsOut::of(value))
        }
        "in" => {
            validate_array_operator_value_or_throw(value, operator, field_name)?;
            let JsValue::Array(items) = value else {
                unreachable!("validated as an array")
            };
            Ok(JsOut::Json(Value::Array(
                validate_and_transform_array_items(items, field_type, field_name)?,
            )))
        }
        "containsAny" => {
            validate_array_operator_value_or_throw(value, operator, field_name)?;
            Ok(JsOut::of(value))
        }
        "eq" | "neq" | "gt" | "gte" | "lt" | "lte" => Ok(JsOut::of(
            validate_and_transform_value_by_field_type(value, field_type, field_name)?,
        )),
        "like" | "ilike" | "startsWith" | "endsWith" | "containsIlike" => {
            validate_string_operator_value_or_throw(value, operator, field_name)?;
            Ok(JsOut::of(value))
        }
        _ => Ok(JsOut::of(value)),
    }
}

/// `Object.entries(value)` for a JSON value: an object's own entries, an array's index entries, a string's one entry
/// per character, nothing for a number or boolean; `null` throws.
fn js_object_entries(value: &Value) -> Result<Vec<(String, Value)>, GqlError> {
    match value {
        Value::Null => Err(GqlError::Type(
            "Cannot convert undefined or null to object".to_string(),
        )),
        Value::Object(map) => Ok(map.iter().map(|(k, v)| (k.clone(), v.clone())).collect()),
        Value::Array(items) => Ok(items
            .iter()
            .enumerate()
            .map(|(index, item)| (index.to_string(), item.clone()))
            .collect()),
        Value::String(text) => Ok(text
            .chars()
            .enumerate()
            .map(|(index, c)| (index.to_string(), Value::String(c.to_string())))
            .collect()),
        Value::Bool(_) | Value::Number(_) => Ok(Vec::new()),
    }
}

/// `validateAndTransformOperatorAndValue`: `filter_value` must be an object (an array passes `typeof`), with exactly
/// one operator that the field type allows; the result is `{ [operator]: transformed value }`.
pub fn validate_and_transform_operator_and_value(
    field_name: &str,
    filter_value: JsValue<'_>,
    field_type: &FieldType,
) -> Result<Map<String, Value>, GqlError> {
    let entries: Vec<(String, Value)> = match filter_value {
        JsValue::Object(map) => map.iter().map(|(k, v)| (k.clone(), v.clone())).collect(),
        JsValue::Array(items) => items
            .iter()
            .enumerate()
            .map(|(index, item)| (index.to_string(), item.clone()))
            .collect(),
        _ => {
            return Err(exception(
                format!("Filter value for field \"{field_name}\" must be an object"),
                "Invalid filter: filter value must be an object".to_string(),
            ))
        }
    };

    if entries.len() != 1 {
        return Err(exception(
            format!(
                "Filter for field \"{field_name}\" must have exactly one operator. {FILTER_RANGE_HINT}"
            ),
            "Invalid filter: exactly one operator per field is required".to_string(),
        ));
    }

    let (operator, value) = &entries[0];

    // validateOperatorForFieldTypeOrThrow
    if matches!(field_type, FieldType::Unknown(_)) {
        return Err(GqlError::Plain(DIDNT_EXPECT_TO_GET_HERE.to_string()));
    }
    let allowed_operators = get_operators_for_field_type(field_type);
    if !allowed_operators.contains(&operator.as_str()) {
        let field_type_text = field_type.as_upstream();
        return Err(exception(
            format!(
                "Operator \"{operator}\" is not valid for field \"{field_name}\" of type {field_type_text} - Allowed operators: {}",
                allowed_operators.join(", ")
            ),
            format!(
                "Invalid filter : Operator \"{operator}\" is not valid for this \"{field_name}\" {field_type_text} field"
            ),
        ));
    }

    let transformed_value = validate_and_transform_value_or_throw(
        operator,
        JsValue::from(value),
        field_type,
        field_name,
    )?;
    let mut out = Map::new();
    out.insert(operator.clone(), transformed_value.into_value());
    Ok(out)
}

// ---- metadata lookups ---------------------------------------------------------------------------------------

/// `Object.prototype` own property names: a plain-object lookup of one of them that is not an own key answers a
/// function (or the prototype object), which `isDefined` accepts.
pub(crate) const OBJECT_PROTOTYPE_KEYS: [&str; 12] = [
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

/// What `fieldIdByName[key]` answers.
#[derive(Debug, Clone, PartialEq)]
pub enum MapEntry<'a> {
    /// An own key: a field id.
    Id(&'a str),
    /// A member of `Object.prototype`: defined, but not a field id (the lookup of it in the field maps fails).
    Prototype,
}

/// `fieldIdBy...[key]` on a plain object.
pub fn lookup<'a>(map: &'a HashMap<String, String>, key: &str) -> Option<MapEntry<'a>> {
    match map.get(key) {
        Some(id) => Some(MapEntry::Id(id)),
        None if OBJECT_PROTOTYPE_KEYS.contains(&key) => Some(MapEntry::Prototype),
        None => None,
    }
}

/// What `flatEntityId.toLowerCase()` throws for a member of `Object.prototype`.
pub const PROTOTYPE_ID_MESSAGE: &str = "flatEntityId.toLowerCase is not a function";

/// `findFlatEntityByIdInFlatEntityMaps` for the id a name lookup answered.
pub fn field_of_entry<'f>(
    entry: Option<MapEntry<'_>>,
    fields: &'f HashMap<String, TailField>,
) -> Result<Option<&'f TailField>, GqlError> {
    match entry {
        Some(MapEntry::Id(id)) => Ok(fields.get(id)),
        Some(MapEntry::Prototype) => Err(GqlError::Type(PROTOTYPE_ID_MESSAGE.to_string())),
        None => Ok(None),
    }
}

/// `FieldMapsForObject`.
#[derive(Debug, Clone, Default)]
pub struct FieldMaps {
    pub field_id_by_name: HashMap<String, String>,
    pub field_id_by_join_column_name: HashMap<String, String>,
}

/// `buildFieldMapsFromFlatObjectMetadata` over the tail metadata view: the fields of the object by its `fieldIds`
/// (ids the maps lack are skipped, morph-relation heads dropped), name -> id and, for MANY_TO_ONE RELATION /
/// MORPH_RELATION fields, `<name>Id` -> id. A relation field without `settings` throws upstream's TypeError.
pub fn build_field_maps(
    fields: &HashMap<String, TailField>,
    object: &TailObject,
) -> Result<FieldMaps, GqlError> {
    let mut maps = FieldMaps::default();
    for field_id in &object.field_ids {
        let Some(field) = fields.get(field_id) else {
            continue;
        };
        if field.is_morph_relation_head() {
            continue;
        }
        maps.field_id_by_name
            .insert(field.name.clone(), field.id.clone());
        if matches!(
            field.field_type,
            FieldType::Relation | FieldType::MorphRelation
        ) {
            let relation_type = match field.attribute("settings") {
                None => {
                    return Err(GqlError::Type(
                        "Cannot read properties of undefined (reading 'relationType')".to_string(),
                    ))
                }
                Some(Value::Null) => {
                    return Err(GqlError::Type(
                        "Cannot read properties of null (reading 'relationType')".to_string(),
                    ))
                }
                Some(settings) => settings.get("relationType").and_then(Value::as_str),
            };
            if relation_type == Some("MANY_TO_ONE") {
                maps.field_id_by_join_column_name
                    .insert(format!("{}Id", field.name), field.id.clone());
            }
        }
    }
    Ok(maps)
}

/// The two entity maps the filter service reads. `objects` is `flatObjectMetadataMaps`, optional upstream.
pub struct FilterMaps<'a> {
    pub objects: Option<&'a HashMap<String, TailObject>>,
    pub fields: &'a HashMap<String, TailField>,
}

impl<'a> FilterMaps<'a> {
    /// Both maps of a [`TailMetadata`].
    pub fn of(metadata: &'a TailMetadata) -> FilterMaps<'a> {
        FilterMaps {
            objects: Some(&metadata.objects),
            fields: &metadata.fields,
        }
    }

    /// Only the field maps (`flatObjectMetadataMaps` is `undefined`).
    pub fn fields_only(metadata: &'a TailMetadata) -> FilterMaps<'a> {
        FilterMaps {
            objects: None,
            fields: &metadata.fields,
        }
    }
}

fn find_field_by_name<'a>(
    field_name: &str,
    object: &TailObject,
    fields: &'a HashMap<String, TailField>,
) -> Result<Option<&'a TailField>, GqlError> {
    let maps = build_field_maps(fields, object)?;
    field_of_entry(lookup(&maps.field_id_by_name, field_name), fields)
}

fn field_type_text(field: &TailField) -> &str {
    field.field_type.as_upstream()
}

/// `COMPARISON_FAMILY_BY_FIELD_TYPE`: number types share one family.
fn comparison_family(field_type: &FieldType) -> Option<&'static str> {
    match field_type {
        FieldType::Date => Some("DATE"),
        FieldType::DateTime => Some("DATE_TIME"),
        FieldType::Number | FieldType::Numeric | FieldType::Position => Some("NUMBER"),
        _ => None,
    }
}

/// `validateFieldReferenceFilterValueOrThrow`: `field` or `relation.field`, the relation only back to the record a
/// relation filter started from, both fields of one comparison family. Returns the (re)joined reference.
#[allow(clippy::too_many_arguments)]
pub fn validate_field_reference_filter_value_or_throw(
    operator: &str,
    value: JsValue<'_>,
    field_metadata: &TailField,
    field_name: &str,
    flat_object_metadata: &TailObject,
    parent_flat_object_metadata: Option<&TailObject>,
    parent_relation_field_metadata: Option<&TailField>,
    flat_field_metadata_maps: &HashMap<String, TailField>,
) -> Result<String, GqlError> {
    let field_reference = match value {
        JsValue::String(text) => {
            parse_field_reference_filter_value(&Value::String(text.to_string()))
        }
        _ => None,
    };
    let Some(field_reference) = field_reference else {
        return Err(exception(
            format!("Operator \"{operator}\" on field \"{field_name}\" expects \"field\" or \"relation.field\""),
            format!("Invalid filter: \"{operator}\" expects a field name"),
        ));
    };
    // the reference parsed, so `value` is that string (it is interpolated into the messages below)
    let value_text = match value {
        JsValue::String(text) => text,
        _ => "",
    };

    let relation_field_name = field_reference.relation_field_name.as_deref();
    let referenced_field_name = field_reference.field_name.as_str();
    let mut referenced_flat_object_metadata = flat_object_metadata;

    if let Some(relation_field_name) = relation_field_name {
        let relation_field_metadata = find_field_by_name(
            relation_field_name,
            flat_object_metadata,
            flat_field_metadata_maps,
        )?;
        let leads_back = match (
            parent_flat_object_metadata,
            parent_relation_field_metadata,
            relation_field_metadata,
        ) {
            (Some(_), Some(parent_relation), Some(relation)) => {
                relation
                    .attribute("relationTargetFieldMetadataId")
                    .and_then(Value::as_str)
                    == Some(parent_relation.id.as_str())
            }
            _ => false,
        };
        if !leads_back {
            return Err(exception(
                format!("Field reference \"{value_text}\" on \"{field_name}\" must go through the relation back to the record the relation filter starts from"),
                format!("Invalid filter: \"{relation_field_name}\" can only reference the record the relation filter starts from"),
            ));
        }
        referenced_flat_object_metadata =
            parent_flat_object_metadata.unwrap_or(flat_object_metadata);
    }

    let referenced_field_metadata = find_field_by_name(
        referenced_field_name,
        referenced_flat_object_metadata,
        flat_field_metadata_maps,
    )?;
    let Some(referenced_field_metadata) = referenced_field_metadata else {
        let name_singular = &referenced_flat_object_metadata.name_singular;
        return Err(exception(
            format!("Object {name_singular} doesn't have any \"{referenced_field_name}\" field to compare \"{field_name}\" with"),
            format!("Invalid filter: {name_singular} object doesn't have any \"{referenced_field_name}\" field."),
        ));
    };

    let family = comparison_family(&field_metadata.field_type);
    if family.is_none() || comparison_family(&referenced_field_metadata.field_type) != family {
        let field_type = field_type_text(field_metadata);
        let referenced_field_type = field_type_text(referenced_field_metadata);
        return Err(exception(
            format!("Cannot compare field \"{field_name}\" of type {field_type} with field \"{value_text}\" of type {referenced_field_type}"),
            format!("Invalid filter: \"{field_name}\" and \"{referenced_field_name}\" cannot be compared"),
        ));
    }

    Ok(match relation_field_name {
        Some(relation_field_name) => format!("{relation_field_name}.{referenced_field_name}"),
        None => referenced_field_name.to_string(),
    })
}

fn throw_use_join_column_instead(key: &str) -> GqlError {
    let join_column_name = format!("{key}Id");
    exception(
        format!("Cannot filter by relation field \"{key}\": use \"{join_column_name}\" instead"),
        format!("Invalid filter: use \"{join_column_name}\" to filter by this relation field"),
    )
}

/// `computeParentRelationHints`.
fn compute_parent_relation_hints(
    parent_relation_field_metadata: Option<&TailField>,
) -> (String, String) {
    let Some(parent) = parent_relation_field_metadata else {
        return (String::new(), String::new());
    };
    let relation_context = format!(" (filtering through relation \"{}\")", parent.name);
    let relation_type = parent
        .attribute("settings")
        .and_then(|settings| settings.get("relationType"))
        .and_then(Value::as_str);
    if relation_type != Some("MANY_TO_ONE") {
        return (relation_context, String::new());
    }
    let join_column_name = format!("{}Id", parent.name);
    (
        relation_context,
        format!(" To filter by the related record id instead, use \"{join_column_name}\"."),
    )
}

/// The recursion state `validateAndTransformFilter` carries.
struct Walk<'a> {
    maps: &'a FilterMaps<'a>,
    parent_relation_field: Option<&'a TailField>,
    parent_object: Option<&'a TailObject>,
}

/// `FilterArgProcessorService.process`: `None` / `null` are returned as they are; any other filter is validated
/// and transformed (numeric strings to numbers, `'true'` to booleans, `in` items one by one).
pub fn process_filter(
    filter: Option<&Value>,
    flat_object_metadata: &TailObject,
    maps: &FilterMaps<'_>,
) -> Result<Option<Value>, GqlError> {
    let Some(filter) = filter else {
        return Ok(None);
    };
    if filter.is_null() {
        return Ok(Some(Value::Null));
    }
    let field_maps = build_field_maps(maps.fields, flat_object_metadata)?;
    let walk = Walk {
        maps,
        parent_relation_field: None,
        parent_object: None,
    };
    validate_and_transform_filter(filter, flat_object_metadata, &field_maps, 0, &walk).map(Some)
}

fn validate_and_transform_filter<'a>(
    filter_object: &Value,
    flat_object_metadata: &'a TailObject,
    field_maps: &FieldMaps,
    depth: usize,
    walk: &Walk<'a>,
) -> Result<Value, GqlError> {
    let mut transformed: Vec<(String, Value)> = Vec::new();

    for (key, value) in js_object_entries(filter_object)? {
        if key == "and" || key == "or" {
            let items = match &value {
                Value::Array(items) => items,
                Value::Null => {
                    return Err(GqlError::Type(
                        "Cannot read properties of null (reading 'map')".to_string(),
                    ))
                }
                _ => return Err(GqlError::Type("value.map is not a function".to_string())),
            };
            let mapped = items
                .iter()
                .map(|nested| {
                    validate_and_transform_filter(
                        nested,
                        flat_object_metadata,
                        field_maps,
                        depth,
                        walk,
                    )
                })
                .collect::<Result<Vec<_>, _>>()?;
            transformed.push((key, Value::Array(mapped)));
            continue;
        }

        if key == "not" {
            let nested = validate_and_transform_filter(
                &value,
                flat_object_metadata,
                field_maps,
                depth,
                walk,
            )?;
            transformed.push((key, nested));
            continue;
        }

        let field_metadata_for_relation =
            resolve_relation_field_metadata_by_name(&key, field_maps, walk.maps.fields);
        if let Some(relation_field) = field_metadata_for_relation {
            let result = validate_and_transform_relation_filter(
                &key,
                &value,
                relation_field,
                flat_object_metadata,
                depth,
                walk,
            )?;
            transformed.push((key, result));
            continue;
        }

        let result = validate_and_transform_field_filter(
            &key,
            &value,
            flat_object_metadata,
            field_maps,
            walk,
        )?;
        transformed.push((key, result));
    }

    // `transformedFilter[key] = ...` on a plain object: array-index keys come first
    Ok(Value::Object(js_order_own_keys(transformed)))
}

/// `resolveRelationFieldMetadataByName`.
fn resolve_relation_field_metadata_by_name<'f>(
    key: &str,
    field_maps: &FieldMaps,
    fields: &'f HashMap<String, TailField>,
) -> Option<&'f TailField> {
    let resolved_by_name = lookup(&field_maps.field_id_by_name, key)?;
    if lookup(&field_maps.field_id_by_join_column_name, key).is_some() {
        return None;
    }
    let MapEntry::Id(id) = resolved_by_name else {
        return None;
    };
    let field = fields.get(id)?;
    matches!(
        field.field_type,
        FieldType::Relation | FieldType::MorphRelation
    )
    .then_some(field)
}

fn validate_and_transform_relation_filter<'a>(
    key: &str,
    filter_value: &Value,
    field_metadata: &'a TailField,
    source_flat_object_metadata: &'a TailObject,
    depth: usize,
    walk: &Walk<'a>,
) -> Result<Value, GqlError> {
    let relation_type = field_metadata
        .attribute("settings")
        .and_then(|settings| settings.get("relationType"))
        .and_then(Value::as_str);
    let is_filterable_relation = relation_type == Some("MANY_TO_ONE")
        || (field_metadata.field_type == FieldType::Relation
            && relation_type == Some("ONE_TO_MANY"));

    if !is_filterable_relation {
        return Err(exception(
            format!("Cannot filter by relation field \"{key}\""),
            format!("Invalid filter: filtering by relation field \"{key}\" is not supported"),
        ));
    }

    if !matches!(filter_value, Value::Object(_) | Value::Array(_)) {
        return Err(throw_use_join_column_instead(key));
    }

    let target_object_metadata_id = field_metadata.relation_target_object_metadata_id.as_deref();
    let (Some(objects), Some(target_object_metadata_id)) =
        (walk.maps.objects, target_object_metadata_id)
    else {
        return Err(throw_use_join_column_instead(key));
    };
    let Some(target_object_metadata) = objects.get(target_object_metadata_id) else {
        return Err(throw_use_join_column_instead(key));
    };

    if depth >= MAX_RELATION_FILTER_DEPTH {
        return Err(exception(
            format!("Relation filter nesting deeper than {MAX_RELATION_FILTER_DEPTH} hop is not supported"),
            "Relation filters can only traverse one relation deep".to_string(),
        ));
    }

    let target_field_maps = build_field_maps(walk.maps.fields, target_object_metadata)?;
    let nested_walk = Walk {
        maps: walk.maps,
        parent_relation_field: Some(field_metadata),
        parent_object: Some(source_flat_object_metadata),
    };
    validate_and_transform_filter(
        filter_value,
        target_object_metadata,
        &target_field_maps,
        depth + 1,
        &nested_walk,
    )
}

fn validate_and_transform_field_filter(
    key: &str,
    filter_value: &Value,
    flat_object_metadata: &TailObject,
    field_maps: &FieldMaps,
    walk: &Walk<'_>,
) -> Result<Value, GqlError> {
    let field_metadata_id = lookup(&field_maps.field_id_by_name, key)
        .or_else(|| lookup(&field_maps.field_id_by_join_column_name, key));

    let Some(field_metadata_id) = field_metadata_id else {
        let name_singular = &flat_object_metadata.name_singular;
        let (relation_context, join_column_hint) =
            compute_parent_relation_hints(walk.parent_relation_field);
        return Err(exception(
            format!("Object {name_singular} doesn't have any \"{key}\" field{relation_context}. Filter keys must be field names or and/or/not, with operators nested under a field: {{ <fieldName>: {{ <operator>: <value> }} }}.{join_column_hint}"),
            format!("Invalid filter : {name_singular} object doesn't have any \"{key}\" field."),
        ));
    };

    let Some(field_metadata) = field_of_entry(Some(field_metadata_id), walk.maps.fields)? else {
        return Err(exception(
            format!("Field metadata not found for field {key}"),
            STANDARD_ERROR_MESSAGE.to_string(),
        ));
    };

    if field_metadata.field_type.is_composite() {
        return validate_and_transform_composite_field_filter(field_metadata, filter_value);
    }

    let transformed_filter_value = validate_and_transform_operator_and_value(
        key,
        JsValue::from(filter_value),
        &field_metadata.field_type,
    )?;

    let (operator, value) = transformed_filter_value
        .iter()
        .next()
        .expect("exactly one operator was validated");
    if !is_field_reference_filter_operator(operator) {
        return Ok(Value::Object(transformed_filter_value));
    }

    let reference = validate_field_reference_filter_value_or_throw(
        operator,
        JsValue::from(value),
        field_metadata,
        key,
        flat_object_metadata,
        walk.parent_object,
        walk.parent_relation_field,
        walk.maps.fields,
    )?;
    let mut out = Map::new();
    out.insert(operator.clone(), Value::String(reference));
    Ok(Value::Object(out))
}

fn validate_and_transform_composite_field_filter(
    field_metadata: &TailField,
    filter_value: &Value,
) -> Result<Value, GqlError> {
    let Some(composite_type) = composite_type_definition(&field_metadata.field_type) else {
        return Err(exception(
            format!(
                "Composite type definition not found for type: {}",
                field_type_text(field_metadata)
            ),
            STANDARD_ERROR_MESSAGE.to_string(),
        ));
    };

    let mut transformed: Vec<(String, Value)> = Vec::new();
    for (sub_field_key, sub_field_filter) in js_object_entries(filter_value)? {
        let Some(sub_field_metadata) = composite_type
            .properties
            .iter()
            .find(|property| property.name == sub_field_key)
        else {
            let sub_field_names: Vec<&str> = composite_type
                .properties
                .iter()
                .map(|property| property.name)
                .collect();
            return Err(exception(
                format!(
                    "Sub field \"{sub_field_key}\" not found for composite type: {}. Available sub fields: {}.",
                    field_type_text(field_metadata),
                    sub_field_names.join(", ")
                ),
                STANDARD_ERROR_MESSAGE.to_string(),
            ));
        };

        let transformed_sub_field_filter = validate_and_transform_operator_and_value(
            &format!("{}.{sub_field_key}", field_metadata.name),
            JsValue::from(&sub_field_filter),
            &sub_field_metadata.field_type,
        )?;

        if transformed_sub_field_filter
            .keys()
            .any(|operator| is_field_reference_filter_operator(operator))
        {
            return Err(exception(
                format!(
                    "Sub field \"{sub_field_key}\" of {} cannot be compared with another field",
                    field_metadata.name
                ),
                "Invalid filter: composite fields cannot be compared with another field"
                    .to_string(),
            ));
        }

        transformed.push((sub_field_key, Value::Object(transformed_sub_field_filter)));
    }
    Ok(Value::Object(js_order_own_keys(transformed)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn tail_field(id: &str, name: &str, field_type: &str, extra: Value) -> Value {
        let mut field = json!({"id": id, "name": name, "type": field_type, "universalIdentifier": format!("{name}-universal-id")});
        if let (Value::Object(target), Value::Object(more)) = (&mut field, extra) {
            target.extend(more);
        }
        field
    }

    // ---- validate-and-transform-operator-and-value.util.spec.ts: 3 cases ----------------------------------------

    #[test]
    fn should_validate_and_transform_single_operator_filter() {
        let filter = json!({"eq": "hello"});
        let result = validate_and_transform_operator_and_value(
            "testField",
            JsValue::from(&filter),
            &FieldType::Text,
        )
        .unwrap();
        assert_eq!(Value::Object(result), json!({"eq": "hello"}));
    }

    #[test]
    fn should_throw_when_filter_value_is_null() {
        let error =
            validate_and_transform_operator_and_value("testField", JsValue::Null, &FieldType::Text)
                .unwrap_err();
        assert!(matches!(
            error,
            GqlError::Port(PortError::CommonQueryRunner(_))
        ));
        assert_eq!(
            error.message(),
            "Filter value for field \"testField\" must be an object"
        );
    }

    #[test]
    fn should_throw_when_filter_has_no_operators() {
        let filter = json!({});
        let error = validate_and_transform_operator_and_value(
            "testField",
            JsValue::from(&filter),
            &FieldType::Text,
        )
        .unwrap_err();
        assert!(matches!(
            error,
            GqlError::Port(PortError::CommonQueryRunner(_))
        ));
        assert_eq!(
            error.message(),
            format!("Filter for field \"testField\" must have exactly one operator. {FILTER_RANGE_HINT}")
        );
    }

    // ---- validate-field-reference-filter-value-or-throw.util.spec.ts: 5 `it` + 4 + 2 table rows = 11 cases -----

    /// The spec's fixture: participant (archivedAt, lastReadAt, thread, workspaceMember) and thread (title,
    /// lastActivityAt, messageCount).
    struct Spec {
        fields: HashMap<String, TailField>,
        participant: TailObject,
        thread_object: TailObject,
    }

    fn spec() -> Spec {
        let fields = vec![
            tail_field("archivedAt-id", "archivedAt", "DATE_TIME", json!({})),
            tail_field("lastReadAt-id", "lastReadAt", "DATE_TIME", json!({})),
            tail_field(
                "thread-id",
                "thread",
                "RELATION",
                json!({"relationTargetFieldMetadataId": "participants-id", "settings": {"relationType": "MANY_TO_ONE"}}),
            ),
            tail_field(
                "workspaceMember-id",
                "workspaceMember",
                "RELATION",
                json!({"relationTargetFieldMetadataId": "participations-id", "settings": {"relationType": "MANY_TO_ONE"}}),
            ),
            tail_field("title-id", "title", "TEXT", json!({})),
            tail_field(
                "lastActivityAt-id",
                "lastActivityAt",
                "DATE_TIME",
                json!({}),
            ),
            tail_field("messageCount-id", "messageCount", "NUMBER", json!({})),
            tail_field(
                "participants-id",
                "participants",
                "RELATION",
                json!({"relationTargetFieldMetadataId": "thread-id", "settings": {"relationType": "ONE_TO_MANY"}}),
            ),
        ];
        let objects = vec![
            json!({"id": "participant-id", "nameSingular": "participant", "fieldIds": ["archivedAt-id", "lastReadAt-id", "thread-id", "workspaceMember-id"]}),
            json!({"id": "thread-id", "nameSingular": "thread", "fieldIds": ["title-id", "lastActivityAt-id", "messageCount-id"]}),
        ];
        let metadata = TailMetadata::from_flat(&objects, &fields);
        Spec {
            participant: metadata.objects["participant-id"].clone(),
            thread_object: metadata.objects["thread-id"].clone(),
            fields: metadata.fields,
        }
    }

    fn validate(
        spec: &Spec,
        operator: &str,
        value: JsValue<'_>,
        inside_relation_filter: bool,
    ) -> Result<String, GqlError> {
        validate_field_reference_filter_value_or_throw(
            operator,
            value,
            &spec.fields["archivedAt-id"],
            "archivedAt",
            &spec.participant,
            inside_relation_filter.then_some(&spec.thread_object),
            inside_relation_filter.then(|| &spec.fields["participants-id"]),
            &spec.fields,
        )
    }

    #[test]
    fn accepts_a_field_of_the_same_object() {
        let spec = spec();
        assert_eq!(
            validate(&spec, "gtField", JsValue::String("lastReadAt"), true).unwrap(),
            "lastReadAt"
        );
    }

    #[test]
    fn accepts_a_field_of_the_record_the_relation_filter_starts_from() {
        let spec = spec();
        assert_eq!(
            validate(
                &spec,
                "ltField",
                JsValue::String("thread.lastActivityAt"),
                true
            )
            .unwrap(),
            "thread.lastActivityAt"
        );
    }

    #[test]
    fn rejects_a_relation_reference_outside_a_relation_filter() {
        let spec = spec();
        let error = validate(
            &spec,
            "ltField",
            JsValue::String("thread.lastActivityAt"),
            false,
        )
        .unwrap_err();
        assert!(error
            .message()
            .contains("must go through the relation back"));
    }

    #[test]
    fn rejects_a_relation_that_does_not_lead_back_to_the_parent_record() {
        let spec = spec();
        let error = validate(
            &spec,
            "ltField",
            JsValue::String("workspaceMember.createdAt"),
            true,
        )
        .unwrap_err();
        assert!(error
            .message()
            .contains("must go through the relation back"));
    }

    #[test]
    fn looks_the_field_up_on_the_object_the_reference_points_to() {
        let spec = spec();
        let error =
            validate(&spec, "gtField", JsValue::String("lastActivityAt"), true).unwrap_err();
        assert!(matches!(
            error,
            GqlError::Port(PortError::CommonQueryRunner(_))
        ));
    }

    #[test]
    fn rejects_a_missing_value_an_empty_name_a_non_string_value_and_a_path_through_two_relations() {
        let spec = spec();
        for value in [
            JsValue::Undefined,
            JsValue::String(""),
            JsValue::Number(42.0),
            JsValue::String("thread.owner.createdAt"),
        ] {
            let error = validate(&spec, "gtField", value, true).unwrap_err();
            assert!(
                matches!(error, GqlError::Port(PortError::CommonQueryRunner(_))),
                "{value:?}"
            );
        }
    }

    #[test]
    fn rejects_comparing_a_date_with_a_text_field_and_a_number_field() {
        let spec = spec();
        for value in ["thread.title", "thread.messageCount"] {
            let error = validate(&spec, "gtField", JsValue::String(value), true).unwrap_err();
            assert!(error.message().contains("Cannot compare field"), "{value}");
        }
    }

    // ---- own -------------------------------------------------------------------------------------------------

    #[test]
    fn short_inputs() {
        let metadata = TailMetadata::from_flat(
            &[json!({"id": "o", "nameSingular": "o", "fieldIds": []})],
            &[],
        );
        let object = &metadata.objects["o"];
        let maps = FilterMaps::of(&metadata);
        assert_eq!(process_filter(None, object, &maps).unwrap(), None);
        assert_eq!(
            process_filter(Some(&Value::Null), object, &maps).unwrap(),
            Some(Value::Null)
        );
        assert_eq!(
            process_filter(Some(&json!({})), object, &maps).unwrap(),
            Some(json!({}))
        );
        assert!(process_filter(Some(&json!({"a": {"eq": 1}})), object, &maps).is_err());
    }

    fn golden_run_fixture(fixtures: &Option<Value>, name: &str) -> TailMetadata {
        let flat = &fixtures.as_ref().expect("fixtures")[name];
        let objects: Vec<Value> = flat["flatObjectMetadatas"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        let fields: Vec<Value> = flat["flatFieldMetadatas"]
            .as_array()
            .cloned()
            .unwrap_or_default();
        TailMetadata::from_flat(&objects, &fields)
    }

    /// Object key order of two values (a tagged number is a leaf).
    fn same_key_order(a: &Value, b: &Value) -> bool {
        match (a, b) {
            (Value::Object(x), Value::Object(y))
                if !x.contains_key("$js") && !y.contains_key("$js") =>
            {
                x.keys().eq(y.keys()) && x.iter().all(|(k, v)| same_key_order(v, &y[k]))
            }
            (Value::Array(x), Value::Array(y)) => {
                x.len() == y.len() && x.iter().zip(y).all(|(p, q)| same_key_order(p, q))
            }
            _ => true,
        }
    }

    #[test]
    fn golden_filter_arg_processor() {
        use crate::golden::{self, clean, js_value_of, tagged_js_value, undefined, Outcome};

        let golden = golden::load(include_str!(
            "../../../contract/js-golden/filter-arg-processor.json"
        ));
        let metadata_by_fixture: HashMap<String, TailMetadata> = ["main", "spec", "nosettings"]
            .iter()
            .map(|name| (name.to_string(), golden_run_fixture(&golden.fixtures, name)))
            .collect();

        let thrown = |error: &GqlError| Outcome::Throws {
            message: error.message().to_string(),
            code: error.code().map(String::from),
            user_friendly_message: match error {
                GqlError::Port(PortError::CommonQueryRunner(e)) => {
                    Some(e.user_friendly_message().to_string())
                }
                _ => None,
            },
        };
        let field_type_of =
            |value: &Value| FieldType::from_upstream(value.as_str().unwrap_or_default());
        let mut order_checked = 0usize;

        let stats = golden::replay("filter-arg-processor", &golden, |row| {
            let function = row.function.as_deref().unwrap_or_default();
            let text = |key: &str| row.input[key].as_str().unwrap_or_default().to_string();
            // a possibly-tagged top-level member
            let member = |key: &str| -> Result<(Option<Value>, Value), String> {
                let raw = row.input.get(key).cloned().unwrap_or_else(undefined);
                let holder = if golden::tag(&raw).is_some() {
                    None
                } else {
                    clean(&raw)?
                };
                Ok((holder, raw))
            };
            match function {
                "process" => {
                    let metadata = &metadata_by_fixture[row.fixture.as_deref().unwrap_or_default()];
                    let object = &metadata.objects[&text("object")];
                    let maps = if row.input["withObjectMaps"] == json!(true) {
                        FilterMaps::of(metadata)
                    } else {
                        FilterMaps::fields_only(metadata)
                    };
                    let filter = match clean(&row.input["filter"]) {
                        Ok(filter) => filter,
                        Err(why) => return Outcome::Unsupported(why),
                    };
                    match process_filter(filter.as_ref(), object, &maps) {
                        Ok(result) => {
                            let got = result.unwrap_or_else(undefined);
                            if let Some(expected) = &row.output {
                                if !same_key_order(expected, &got) {
                                    return Outcome::Unsupported("KEY ORDER differs".to_string());
                                }
                                order_checked += 1;
                            }
                            Outcome::Output(got)
                        }
                        Err(error) => thrown(&error),
                    }
                }
                "validateAndTransformOperatorAndValue" => {
                    let (holder, raw) = match member("filterValue") {
                        Ok(pair) => pair,
                        Err(why) => return Outcome::Unsupported(why),
                    };
                    let value = match js_value_of(&raw, &holder) {
                        Ok(value) => value,
                        Err(why) => return Outcome::Unsupported(why),
                    };
                    match validate_and_transform_operator_and_value(
                        &text("fieldName"),
                        value,
                        &field_type_of(&row.input["type"]),
                    ) {
                        Ok(result) => Outcome::Output(Value::Object(result)),
                        Err(error) => thrown(&error),
                    }
                }
                "validateAndTransformValueOrThrow"
                | "validateAndTransformValueByFieldType"
                | "parseBooleanFromStringValue" => {
                    let (holder, raw) = match member("value") {
                        Ok(pair) => pair,
                        Err(why) => return Outcome::Unsupported(why),
                    };
                    let value = match js_value_of(&raw, &holder) {
                        Ok(value) => value,
                        Err(why) => return Outcome::Unsupported(why),
                    };
                    let field_type = field_type_of(&row.input["type"]);
                    let result = match function {
                        "parseBooleanFromStringValue" => {
                            return Outcome::Output(tagged_js_value(
                                &parse_boolean_from_string_value(value),
                            ))
                        }
                        "validateAndTransformValueByFieldType" => {
                            validate_and_transform_value_by_field_type(
                                value,
                                &field_type,
                                "testField",
                            )
                            .map(JsOut::of)
                        }
                        _ => validate_and_transform_value_or_throw(
                            &text("operator"),
                            value,
                            &field_type,
                            "testField",
                        ),
                    };
                    match result {
                        Ok(JsOut::Undefined) => Outcome::Output(undefined()),
                        Ok(JsOut::Number(number)) => Outcome::Output(golden::num(number)),
                        Ok(JsOut::Json(value)) => Outcome::Output(value),
                        Err(error) => thrown(&error),
                    }
                }
                "validateFieldReferenceFilterValueOrThrow" => {
                    let metadata = &metadata_by_fixture[row.fixture.as_deref().unwrap_or_default()];
                    let (holder, raw) = match member("value") {
                        Ok(pair) => pair,
                        Err(why) => return Outcome::Unsupported(why),
                    };
                    let value = match js_value_of(&raw, &holder) {
                        Ok(value) => value,
                        Err(why) => return Outcome::Unsupported(why),
                    };
                    let field = &metadata.fields[&text("fieldId")];
                    let object = &metadata.objects[&text("objectId")];
                    let parent_object = row.input["parentObjectId"]
                        .as_str()
                        .map(|id| &metadata.objects[id]);
                    let parent_field = row.input["parentRelationFieldId"]
                        .as_str()
                        .map(|id| &metadata.fields[id]);
                    match validate_field_reference_filter_value_or_throw(
                        &text("operator"),
                        value,
                        field,
                        &text("fieldName"),
                        object,
                        parent_object,
                        parent_field,
                        &metadata.fields,
                    ) {
                        Ok(reference) => Outcome::Output(Value::String(reference)),
                        Err(error) => thrown(&error),
                    }
                }
                other => Outcome::Unsupported(format!("function {other}")),
            }
        });
        assert_eq!(stats.replayed, 11290, "every row replayed ({stats:?})");
        assert_eq!(stats.not_expressible + stats.optional_skipped, 0);
        assert!(
            order_checked >= 1000,
            "key order compared on {order_checked} process rows"
        );
    }
}
