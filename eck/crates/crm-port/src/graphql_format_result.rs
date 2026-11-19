//! Q-049 `graphql_format_result`: a resolver's result shaped into the exact JSON the GraphQL client selected.
//!
//! Ports
//! - `packages/twenty-server/src/engine/api/graphql/direct-execution/utils/graphql-format-result-from-selected-fields.util.ts`
//!   (`graphQLFormatResultFromSelectedFields` and every private helper) -> [`graphql_format_result_from_selected_fields`];
//! - `packages/twenty-server/src/engine/api/graphql/direct-execution/utils/graphql-is-resolver-output-type.util.ts`
//!   -> [`is_object_record`], [`is_object_record_array`], [`is_connection`], [`is_connection_array`],
//!   [`is_group_by_connection`];
//! - `getCompositeSubFieldObjectTypeName` of
//!   `packages/twenty-server/src/engine/api/graphql/workspace-schema-builder/utils/get-composite-sub-field-gql-types.util.ts`
//!   with the object types `graphql-types/object/{actor-context,additional-phones,secondary-links}.object-type.ts` ->
//!   [`get_composite_sub_field_object_type_name`]. The graphql-js calls (`getNamedType` unwraps the
//!   `GraphQLList(GraphQLNonNull(...))` wrappers of AdditionalPhones / SecondaryLinks; `isObjectType` is false for the
//!   `GraphQLString` items of EMAILS `additionalEmails`) disappear into a three-row table; the table is pinned by 308
//!   golden rows produced with the real function and graphql-js 16.8.1 (every composite type x every sub-field name,
//!   unknown names and `Object.prototype` member names such as `constructor` / `__proto__`, which read a prototype
//!   member without an `output` and so give undefined).
//!
//! The contract is upstream's spec (3 cases, ported) plus `eck/contract/js-golden/tail-format-result.json` (run of the
//! real function, `tail-tools/gen_format_result.js`); outputs are compared as SERIALISED JSON strings, since key
//! order (= selection order) is the point of this step.
//!
//! ## Inputs
//! - `result` is `None` for `undefined`; values use the golden encoding (`{"$js":"undefined"}` for an own
//!   `undefined` property, `{"$js":"Date",...}` for a `Date`, which has no readable properties here).
//! - `selected_fields` is the selection map of `getResolverSelectedFields` (Q-045, ported by another worker as
//!   `resolver_selected_fields`): field name -> sub-selection (`{}` for a leaf), arguments under `__arguments`. It is a
//!   parameter, any JSON value (upstream reads it with `Object.entries` / `Object.keys` / `in`).
//! - `objectIdByNameSingular` is [`TailMetadata::object_id_by_name_singular`]; upstream's `method` is never read and
//!   is not a parameter.
//!
//! ## Output
//! `None` only for an `undefined` result. `undefined` members are omitted, `-0` from `Number()` is written `0` (what
//! `JSON.stringify` does), Dates stay tagged.
//!
//! ## Subsets (declared)
//! - Property reads on primitives model string / array indices and `length` only (`'abc'.length`); a selected key
//!   that names an `Object.prototype` member (`toString`, `constructor`) reads as undefined here, while JS reads the
//!   inherited function (a record never has such a GraphQL field).
//! - `'__typename' in selectedFields` on a non-object selection is `false` here (JS throws a TypeError).
//! - Integral `Number()` results of 2^63 and more are written as floats (`1e20`), JS writes all digits below 1e21.

use crate::object_records_to_connection::{defined_or_none, js_member, js_tag, output_clone};
use crate::port_errors::{
    GraphqlDirectExecutionException, GraphqlDirectExecutionExceptionCode, PortError,
    STANDARD_ERROR_MESSAGE,
};
use crate::shared_basics::{
    get_connection_typename, get_edge_typename, get_group_by_connection_typename,
    get_node_typename, pascal_case,
};
use crate::tail_js_number::js_string_to_number;
use crate::tail_metadata::{TailField, TailMetadata};
use crm_core::metadata::FieldType;
use serde_json::{Map, Value};
use std::cell::RefCell;
use std::collections::HashMap;

/// What the formatter raises.
#[derive(Debug, Clone, PartialEq)]
pub enum FormatError {
    /// `GraphqlDirectExecutionException` INVALID_RESULT_TYPE.
    Port(PortError),
    /// A JS runtime `TypeError` (reading a property of null / undefined, `Object.entries(null)`, `x.map` on a
    /// non-array), message as Node prints it (pinned by golden rows).
    TypeError(String),
}

impl FormatError {
    pub fn message(&self) -> &str {
        match self {
            FormatError::Port(e) => e.message(),
            FormatError::TypeError(m) => m,
        }
    }

    pub fn code(&self) -> Option<&str> {
        match self {
            FormatError::Port(e) => e.code(),
            FormatError::TypeError(_) => None,
        }
    }

    pub fn user_friendly_message(&self) -> Option<&str> {
        match self {
            FormatError::Port(e) => e.user_friendly_message(),
            FormatError::TypeError(_) => None,
        }
    }
}

// ---- JS helpers -------------------------------------------------------------------------------------------------

/// `isObject` of @sniptt/guards (`build/guards/structural.js` line 13-15: `!isNull(term) && typeof term ===
/// 'object'`): arrays and Dates included.
fn is_object(value: Option<&Value>) -> bool {
    match defined_or_none(value) {
        None => false,
        Some(v) => match js_tag(v) {
            Some(tag) => tag == "Date" || tag == "Set",
            None => v.is_object() || v.is_array(),
        },
    }
}

/// `key in value` for an object value (own keys, `undefined`-valued ones included).
fn has_key(value: Option<&Value>, key: &str) -> bool {
    match defined_or_none(value) {
        Some(v) if js_tag(v).is_none() => v.as_object().is_some_and(|o| o.contains_key(key)),
        _ => false,
    }
}

fn is_defined(value: Option<&Value>) -> bool {
    matches!(defined_or_none(value), Some(v) if !v.is_null())
}

/// `isNonEmptyString` of @sniptt/guards (`build/guards/convenience.js` line 14-16: a string of length > 0).
fn non_empty_string(value: &Value) -> Option<&str> {
    value.as_str().filter(|s| !s.is_empty())
}

/// `Object.entries(value)` (keys with their values); `null` / `undefined` raise Node's TypeError.
fn object_entries(value: Option<&Value>) -> Result<Vec<(String, Option<Value>)>, FormatError> {
    match defined_or_none(value) {
        None | Some(Value::Null) => Err(FormatError::TypeError(
            "Cannot convert undefined or null to object".to_string(),
        )),
        Some(v) if js_tag(v).is_some() => Ok(Vec::new()),
        Some(Value::Object(map)) => Ok(map
            .iter()
            .map(|(k, v)| (k.clone(), defined_or_none(Some(v)).cloned()))
            .collect()),
        Some(Value::Array(items)) => Ok(items
            .iter()
            .enumerate()
            .map(|(i, v)| (i.to_string(), defined_or_none(Some(v)).cloned()))
            .collect()),
        Some(Value::String(text)) => Ok(text
            .encode_utf16()
            .enumerate()
            .map(|(i, unit)| {
                (
                    i.to_string(),
                    Some(Value::String(String::from_utf16_lossy(&[unit]))),
                )
            })
            .collect()),
        Some(_) => Ok(Vec::new()),
    }
}

/// `isEmptyObject` of twenty-shared (`utils/validation/isEmptyObject.ts`: `isObject(obj) && Object.keys(obj).length
/// === 0`).
fn is_empty_object(value: Option<&Value>) -> bool {
    is_object(value) && object_entries(value).is_ok_and(|entries| entries.is_empty())
}

/// `base[key]` without `?.`: a null / undefined base raises Node's TypeError.
fn read(base: Option<&Value>, key: &str) -> Result<Option<Value>, FormatError> {
    match defined_or_none(base) {
        None => Err(FormatError::TypeError(format!(
            "Cannot read properties of undefined (reading '{key}')"
        ))),
        Some(Value::Null) => Err(FormatError::TypeError(format!(
            "Cannot read properties of null (reading '{key}')"
        ))),
        Some(v) => Ok(js_member(v, key)),
    }
}

/// `value ?? null`.
fn or_null(value: Option<Value>) -> Value {
    value.unwrap_or(Value::Null)
}

/// A finite JS number as JSON writes it (`-0` as `0`, integral values without a fraction).
fn number_value(number: f64) -> Value {
    if number == 0.0 {
        return Value::from(0);
    }
    if number.fract() == 0.0 && number.abs() < 9.2e18 {
        return Value::from(number as i64);
    }
    serde_json::Number::from_f64(number).map_or(Value::Null, Value::Number)
}

/// `isNonEmptyString(v) && isFinite(Number(v)) ? Number(v) : v` (`Number` = `tail_js_number::js_string_to_number`,
/// replayed against every string row of `js-Number.json` there).
fn numeric_string_to_number(value: &Value) -> Option<Value> {
    let text = non_empty_string(value)?;
    let number = js_string_to_number(text);
    number.is_finite().then(|| number_value(number))
}

// ---- resolver output type guards ---------------------------------------------------------------------------------

/// `isObjectRecord`: a non-array object with an `id` key.
pub fn is_object_record(result: Option<&Value>) -> bool {
    !matches!(defined_or_none(result), Some(Value::Array(_)))
        && is_object(result)
        && has_key(result, "id")
}

/// `isObjectRecordArray` (`[]` is one).
pub fn is_object_record_array(result: Option<&Value>) -> bool {
    match defined_or_none(result) {
        Some(Value::Array(items)) => items.iter().all(|item| is_object_record(Some(item))),
        _ => false,
    }
}

/// `isConnection`: an object with `edges` and `pageInfo` keys.
pub fn is_connection(result: Option<&Value>) -> bool {
    is_object(result) && has_key(result, "edges") && has_key(result, "pageInfo")
}

/// `isConnectionArray`.
pub fn is_connection_array(result: Option<&Value>) -> bool {
    match defined_or_none(result) {
        Some(Value::Array(items)) => items.iter().all(|item| is_connection(Some(item))),
        _ => false,
    }
}

/// `isGroupByConnection`: a connection with a `groupByDimensionValues` key.
pub fn is_group_by_connection(result: Option<&Value>) -> bool {
    is_connection(result) && has_key(result, "groupByDimensionValues")
}

/// `getCompositeSubFieldObjectTypeName`: the GraphQL object type name of a composite sub-field whose RAW_JSON value
/// has a known shape. Every other (type, property) pair - EMAILS `additionalEmails` included, whose named type is
/// `String` - gives `None`.
pub fn get_composite_sub_field_object_type_name(
    field_type: &FieldType,
    property_name: &str,
) -> Option<&'static str> {
    match (field_type, property_name) {
        (FieldType::Phones, "additionalPhones") => Some("AdditionalPhone"),
        (FieldType::Links, "secondaryLinks") => Some("SecondaryLink"),
        (FieldType::Actor, "context") => Some("ActorContext"),
        _ => None,
    }
}

// ---- the formatter -----------------------------------------------------------------------------------------------

struct RelationInfo {
    target_object_name_singular: String,
    relation_type: Option<Value>,
}

struct Formatter<'m> {
    metadata: &'m TailMetadata,
    /// `fieldMetadataByNameCache`.
    field_metadata_by_name_cache: RefCell<HashMap<String, HashMap<String, &'m TailField>>>,
}

impl<'m> Formatter<'m> {
    /// `findFieldMetadataByName` over `getOrBuildFieldMetadataByNameMap` (fields missing from the map are skipped,
    /// a later field with the same name wins).
    fn find_field_metadata_by_name(
        &self,
        object_name_singular: &str,
        field_name: &str,
    ) -> Option<&'m TailField> {
        let mut cache = self.field_metadata_by_name_cache.borrow_mut();
        let map = cache
            .entry(object_name_singular.to_string())
            .or_insert_with(|| {
                let mut map = HashMap::new();
                if let Some(object) = self.metadata.object_by_name_singular(object_name_singular) {
                    for field_id in &object.field_ids {
                        if let Some(field) = self.metadata.field_or_none(field_id) {
                            map.insert(field.name.clone(), field);
                        }
                    }
                }
                map
            });
        map.get(field_name).copied()
    }

    /// `findRelationInfo`; reading `settings.relationType` of a field without `settings` raises the TypeError.
    fn find_relation_info(
        &self,
        object_name_singular: &str,
        field_name: &str,
    ) -> Result<Option<RelationInfo>, FormatError> {
        let Some(field) = self.find_field_metadata_by_name(object_name_singular, field_name) else {
            return Ok(None);
        };
        if !field.is_morph_or_relation() {
            return Ok(None);
        }
        let Some(target) = field
            .relation_target_object_metadata_id
            .as_deref()
            .and_then(|id| self.metadata.object_or_none(id))
        else {
            return Ok(None);
        };
        let relation_type = read(field.attribute("settings"), "relationType")?;
        Ok(Some(RelationInfo {
            target_object_name_singular: target.name_singular.clone(),
            relation_type,
        }))
    }

    /// `backfillNullValuesAndComputeTypeNameForObjectRecord`.
    fn object_record(
        &self,
        record: Option<&Value>,
        selected_fields: Option<&Value>,
        object_name_singular: &str,
    ) -> Result<Value, FormatError> {
        let mut formatted = Map::new();
        for (key, sub_fields) in requested_field_entries(selected_fields)? {
            if key == "__typename" {
                formatted.insert(key, Value::String(get_node_typename(object_name_singular)));
                continue;
            }
            let value = read(record, &key)?;
            let Some(value) = value.filter(|v| !v.is_null()) else {
                formatted.insert(key, Value::Null);
                continue;
            };
            let has_nested_fields =
                is_defined(sub_fields.as_ref()) && !is_empty_object(sub_fields.as_ref());
            if !has_nested_fields {
                formatted.insert(key, output_clone(&value));
                continue;
            }

            if let Some(relation) = self.find_relation_info(object_name_singular, &key)? {
                let shaped = if relation.relation_type.as_ref().and_then(|v| v.as_str())
                    == Some("ONE_TO_MANY")
                {
                    self.connection(
                        &value,
                        sub_fields.as_ref(),
                        &relation.target_object_name_singular,
                    )?
                } else {
                    self.object_record(
                        Some(&value),
                        sub_fields.as_ref(),
                        &relation.target_object_name_singular,
                    )?
                };
                formatted.insert(key, shaped);
                continue;
            }

            let field = self.find_field_metadata_by_name(object_name_singular, &key);
            if let Some(field) = field.filter(|f| f.field_type.is_composite()) {
                let shaped = composite_field(&value, sub_fields.as_ref(), &field.field_type)?;
                formatted.insert(key, shaped);
                continue;
            }
            if field.is_some_and(|f| f.field_type == FieldType::Number) {
                if let Some(number) = numeric_string_to_number(&value) {
                    formatted.insert(key, number);
                    continue;
                }
            }
            formatted.insert(key, output_clone(&value));
        }
        Ok(Value::Object(formatted))
    }

    /// `backfillNullValuesAndComputeTypeNameForConnection` (`connection` is never null / undefined here).
    fn connection(
        &self,
        connection: &Value,
        selected_fields: Option<&Value>,
        object_name_singular: &str,
    ) -> Result<Value, FormatError> {
        let mut formatted = Map::new();
        let page_info_values = js_member(connection, "pageInfo");

        for (key, sub_fields) in requested_field_entries(selected_fields)? {
            if key == "__typename" {
                formatted.insert(
                    key,
                    Value::String(get_connection_typename(object_name_singular)),
                );
                continue;
            }

            if key == "edges" {
                let edges = match js_member(connection, "edges") {
                    Some(Value::Array(edges)) => edges,
                    None => {
                        return Err(FormatError::TypeError(
                            "Cannot read properties of undefined (reading 'map')".to_string(),
                        ))
                    }
                    Some(Value::Null) => {
                        return Err(FormatError::TypeError(
                            "Cannot read properties of null (reading 'map')".to_string(),
                        ))
                    }
                    Some(_) => {
                        return Err(FormatError::TypeError(
                            "connection.edges.map is not a function".to_string(),
                        ))
                    }
                };
                let mut formatted_edges = Vec::with_capacity(edges.len());
                for edge in &edges {
                    let edge = defined_or_none(Some(edge));
                    let mut edge_formatted = Map::new();
                    for (edge_key, edge_sub_fields) in object_entries(sub_fields.as_ref())? {
                        match edge_key.as_str() {
                            "__typename" => {
                                edge_formatted.insert(
                                    edge_key,
                                    Value::String(get_edge_typename(object_name_singular)),
                                );
                            }
                            "cursor" => {
                                // `edgeFormatted.cursor = edge.cursor`: undefined is written as nothing
                                match read(edge, "cursor")? {
                                    Some(cursor) => {
                                        edge_formatted.insert(edge_key, output_clone(&cursor));
                                    }
                                    None => {
                                        edge_formatted.shift_remove(&edge_key);
                                    }
                                }
                            }
                            "node" => {
                                let node = read(edge, "node")?;
                                let shaped = self.object_record(
                                    node.as_ref(),
                                    edge_sub_fields.as_ref(),
                                    object_name_singular,
                                )?;
                                edge_formatted.insert(edge_key, shaped);
                            }
                            _ => {}
                        }
                    }
                    formatted_edges.push(Value::Object(edge_formatted));
                }
                formatted.insert(key, Value::Array(formatted_edges));
                continue;
            }

            if key == "pageInfo" {
                let mut page_info = Map::new();
                for (page_info_key, _) in object_entries(sub_fields.as_ref())? {
                    if page_info_key == "__typename" {
                        page_info.insert(page_info_key, Value::String("PageInfo".to_string()));
                        continue;
                    }
                    let value = read(page_info_values.as_ref(), &page_info_key)?;
                    page_info.insert(
                        page_info_key,
                        output_clone(&or_null(value.filter(|v| !v.is_null()))),
                    );
                }
                formatted.insert(key, Value::Object(page_info));
                continue;
            }

            let raw = or_null(js_member(connection, &key).filter(|v| !v.is_null()));
            let shaped = numeric_string_to_number(&raw).unwrap_or_else(|| output_clone(&raw));
            formatted.insert(key, shaped);
        }
        Ok(Value::Object(formatted))
    }

    /// `backfillNullValuesAndComputeTypeNameForGroupByConnection`.
    fn group_by_connection(
        &self,
        connection: &Value,
        selected_fields: &Value,
        object_name_singular: &str,
    ) -> Result<Value, FormatError> {
        let mut formatted =
            match self.connection(connection, Some(selected_fields), object_name_singular)? {
                Value::Object(map) => map,
                _ => Map::new(),
            };
        if has_key(Some(selected_fields), "__typename") {
            formatted.insert(
                "__typename".to_string(),
                Value::String(get_group_by_connection_typename(object_name_singular)),
            );
        }
        if has_key(Some(selected_fields), "groupByDimensionValues") {
            match js_member(connection, "groupByDimensionValues") {
                Some(value) => {
                    formatted.insert("groupByDimensionValues".to_string(), output_clone(&value));
                }
                None => {
                    formatted.shift_remove("groupByDimensionValues");
                }
            }
        }
        Ok(Value::Object(formatted))
    }
}

/// `getRequestedFieldEntries`: `Object.entries(selectedFields)` without `__arguments`.
fn requested_field_entries(
    selected_fields: Option<&Value>,
) -> Result<Vec<(String, Option<Value>)>, FormatError> {
    Ok(object_entries(selected_fields)?
        .into_iter()
        .filter(|(key, _)| key != "__arguments")
        .collect())
}

/// `backfillNullValuesAndComputeTypeNameForCompositeField` (`record` is defined and not null).
fn composite_field(
    record: &Value,
    selected_fields: Option<&Value>,
    field_type: &FieldType,
) -> Result<Value, FormatError> {
    let mut formatted = Map::new();
    for (key, sub_fields) in object_entries(selected_fields)? {
        if key == "__typename" {
            formatted.insert(key, Value::String(pascal_case(field_type.as_upstream())));
            continue;
        }
        let value = or_null(js_member(record, &key).filter(|v| !v.is_null()));
        let type_name = get_composite_sub_field_object_type_name(field_type, &key);
        let Some(type_name) = type_name.filter(|_| {
            !value.is_null()
                && is_defined(sub_fields.as_ref())
                && !is_empty_object(sub_fields.as_ref())
        }) else {
            formatted.insert(key, output_clone(&value));
            continue;
        };
        let shaped = match &value {
            Value::Array(items) => Value::Array(
                items
                    .iter()
                    .map(|item| {
                        composite_sub_field(Some(item), sub_fields.as_ref(), type_name)
                            .unwrap_or(Value::Null)
                    })
                    .collect(),
            ),
            other => composite_sub_field(Some(other), sub_fields.as_ref(), type_name)
                .unwrap_or(Value::Null),
        };
        formatted.insert(key, shaped);
    }
    Ok(Value::Object(formatted))
}

/// `backfillNullValuesAndComputeTypeNameForCompositeSubField` (`None` = `undefined`). `selected_fields` is defined
/// and not an empty object here, so `Object.keys` cannot throw.
fn composite_sub_field(
    value: Option<&Value>,
    selected_fields: Option<&Value>,
    type_name: &str,
) -> Option<Value> {
    let value = defined_or_none(value)?;
    let is_object_value = match js_tag(value) {
        Some(tag) => tag == "Date",
        None => value.is_object(),
    };
    if value.is_null() || !is_object_value {
        return Some(output_clone(value));
    }
    let mut formatted = Map::new();
    for (key, _) in object_entries(selected_fields).unwrap_or_default() {
        let shaped = if key == "__typename" {
            Value::String(type_name.to_string())
        } else {
            output_clone(&or_null(js_member(value, &key).filter(|v| !v.is_null())))
        };
        formatted.insert(key, shaped);
    }
    Some(Value::Object(formatted))
}

/// `graphQLFormatResultFromSelectedFields(result, selectedFields, objectNameSingular, input)`.
pub fn graphql_format_result_from_selected_fields(
    result: Option<&Value>,
    selected_fields: &Value,
    object_name_singular: &str,
    metadata: &TailMetadata,
) -> Result<Option<Value>, FormatError> {
    let formatter = Formatter {
        metadata,
        field_metadata_by_name_cache: RefCell::new(HashMap::new()),
    };
    let result = defined_or_none(result);
    let selected = Some(selected_fields);

    if is_object_record(result) {
        return formatter
            .object_record(result, selected, object_name_singular)
            .map(Some);
    }
    if is_object_record_array(result) {
        let items = result
            .and_then(|r| r.as_array())
            .cloned()
            .unwrap_or_default();
        let mut out = Vec::with_capacity(items.len());
        for item in &items {
            out.push(formatter.object_record(Some(item), selected, object_name_singular)?);
        }
        return Ok(Some(Value::Array(out)));
    }
    if let Some(connection) = result.filter(|r| is_group_by_connection(Some(r))) {
        return formatter
            .group_by_connection(connection, selected_fields, object_name_singular)
            .map(Some);
    }
    if let Some(connection) = result.filter(|r| is_connection(Some(r))) {
        return formatter
            .connection(connection, selected, object_name_singular)
            .map(Some);
    }
    if is_connection_array(result) {
        let items = result
            .and_then(|r| r.as_array())
            .cloned()
            .unwrap_or_default();
        let mut out = Vec::with_capacity(items.len());
        for item in &items {
            out.push(formatter.connection(item, selected, object_name_singular)?);
        }
        return Ok(Some(Value::Array(out)));
    }
    match result {
        None => Ok(None),
        Some(Value::Null) => Ok(Some(Value::Null)),
        Some(_) => Err(FormatError::Port(PortError::GraphqlDirectExecution(
            GraphqlDirectExecutionException::new(
                "Invalid result type",
                GraphqlDirectExecutionExceptionCode::InvalidResultType,
                STANDARD_ERROR_MESSAGE,
            ),
        ))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tail_support::golden;
    use serde_json::json;

    /// The metadata of upstream's spec: object `person` with one PHONES field `phones`.
    fn spec_metadata() -> TailMetadata {
        TailMetadata::from_flat(
            &[
                json!({"id":"person-object-id","universalIdentifier":"person-object-id","nameSingular":"person","fieldIds":["phones-field-id"]}),
            ],
            &[
                json!({"id":"phones-field-id","universalIdentifier":"phones-field-id","objectMetadataId":"person-object-id","name":"phones","type":"PHONES"}),
            ],
        )
    }

    fn format_person(phones: Value) -> Value {
        let metadata = spec_metadata();
        graphql_format_result_from_selected_fields(
            Some(&json!({"id":"record-id","phones":phones})),
            &json!({"phones":{"primaryPhoneNumber":{},"additionalPhones":{"number":{},"countryCode":{},"__typename":{}}}}),
            "person",
            &metadata,
        )
        .unwrap()
        .unwrap()
    }

    // upstream spec: 'projects selected sub-fields of an object-typed composite sub-field'
    #[test]
    fn projects_selected_sub_fields_of_an_object_typed_composite_sub_field() {
        assert_eq!(
            format_person(
                json!({"primaryPhoneNumber":"123456789","additionalPhones":[{"number":"987654321","callingCode":"+33"}]})
            )
            .to_string(),
            json!({"phones":{"primaryPhoneNumber":"123456789","additionalPhones":[{"number":"987654321","countryCode":null,"__typename":"AdditionalPhone"}]}}).to_string()
        );
    }

    // upstream spec: 'passes through a composite sub-field value that is not an object list'
    #[test]
    fn passes_through_a_composite_sub_field_value_that_is_not_an_object_list() {
        assert_eq!(
            format_person(
                json!({"primaryPhoneNumber":"123456789","additionalPhones":"[{\"number\":\"987654321\"}]"})
            )
            .to_string(),
            json!({"phones":{"primaryPhoneNumber":"123456789","additionalPhones":"[{\"number\":\"987654321\"}]"}}).to_string()
        );
    }

    // upstream spec: 'leaves the arguments of a selected connection out of the response'
    #[test]
    fn leaves_the_arguments_of_a_selected_connection_out_of_the_response() {
        let metadata = spec_metadata();
        let out = graphql_format_result_from_selected_fields(
            Some(&json!({"edges":[],"pageInfo":{"hasNextPage":false,"hasPreviousPage":false},"totalCount":3})),
            &json!({"__arguments":{"first":1},"totalCount":{}}),
            "person",
            &metadata,
        )
        .unwrap()
        .unwrap();
        assert_eq!(out.to_string(), json!({"totalCount":3}).to_string());
    }

    // own: the unknown-shape branch and null / undefined pass-through
    #[test]
    fn invalid_result_type_and_nullish_results() {
        let metadata = spec_metadata();
        let error = graphql_format_result_from_selected_fields(
            Some(&json!("x")),
            &json!({}),
            "person",
            &metadata,
        )
        .unwrap_err();
        assert_eq!(error.message(), "Invalid result type");
        assert_eq!(error.code(), Some("INVALID_RESULT_TYPE"));
        assert_eq!(
            graphql_format_result_from_selected_fields(None, &json!({}), "person", &metadata),
            Ok(None)
        );
        assert_eq!(
            graphql_format_result_from_selected_fields(
                Some(&Value::Null),
                &json!({}),
                "person",
                &metadata
            ),
            Ok(Some(Value::Null))
        );
    }

    // own: key order is the selection order, missing values are null, __typename computed in place
    #[test]
    fn selection_order_null_backfill_and_typename() {
        let metadata = spec_metadata();
        let out = graphql_format_result_from_selected_fields(
            Some(&json!({"phones":null,"id":"r","extra":1})),
            &json!({"missing":{},"__typename":{},"id":{},"phones":{"x":{}}}),
            "person",
            &metadata,
        )
        .unwrap()
        .unwrap();
        assert_eq!(
            out.to_string(),
            r#"{"missing":null,"__typename":"Person","id":"r","phones":null}"#
        );
    }

    // own: Number() of NUMBER fields and aggregates; -0 is written 0
    #[test]
    fn numeric_strings() {
        assert_eq!(numeric_string_to_number(&json!("1e3")), Some(json!(1000)));
        assert_eq!(numeric_string_to_number(&json!("-0")), Some(json!(0)));
        assert_eq!(numeric_string_to_number(&json!("0.5")), Some(json!(0.5)));
        assert_eq!(numeric_string_to_number(&json!("Infinity")), None);
        assert_eq!(numeric_string_to_number(&json!("")), None);
        assert_eq!(numeric_string_to_number(&json!(5)), None);
    }

    /// The golden encoding of an output, turned into what `JSON.stringify` writes: undefined members dropped, `-0`
    /// written `0`.
    fn as_json(value: &Value) -> Value {
        match golden::tag(value) {
            Some("-0") => json!(0),
            Some(_) => value.clone(),
            None => match value {
                Value::Object(map) => Value::Object(
                    map.iter()
                        .filter(|(_, v)| !golden::is_undefined(v))
                        .map(|(k, v)| (k.clone(), as_json(v)))
                        .collect(),
                ),
                Value::Array(items) => Value::Array(
                    items
                        .iter()
                        .map(|v| {
                            if golden::is_undefined(v) {
                                Value::Null
                            } else {
                                as_json(v)
                            }
                        })
                        .collect(),
                ),
                other => other.clone(),
            },
        }
    }

    #[test]
    fn golden_tail_format_result() {
        let text = include_str!("../../../contract/js-golden/tail-format-result.json");
        let doc: Value = serde_json::from_str(text).unwrap();
        let rows = golden::rows(text);
        let fixture = &doc["fixtures"]["main"];
        let metadata = TailMetadata::from_flat(
            fixture["flatObjectMetadatas"].as_array().unwrap(),
            fixture["flatFieldMetadatas"].as_array().unwrap(),
        );
        let (mut replayed, mut failures) = (0usize, Vec::new());
        for (index, row) in rows.iter().enumerate() {
            let input = &row["input"];
            let function = row["function"].as_str().unwrap();
            let got: Result<Option<Value>, FormatError> = match function {
                "graphQLFormatResultFromSelectedFields" => {
                    graphql_format_result_from_selected_fields(
                        golden::get(input, "result"),
                        &input["selectedFields"],
                        input["objectNameSingular"].as_str().unwrap(),
                        &metadata,
                    )
                }
                "getCompositeSubFieldObjectTypeName" => {
                    Ok(get_composite_sub_field_object_type_name(
                        &FieldType::from_upstream(input["fieldMetadataType"].as_str().unwrap()),
                        input["propertyName"].as_str().unwrap(),
                    )
                    .map(|name| json!(name)))
                }
                "typename" => {
                    let name = input["name"].as_str().unwrap();
                    Ok(Some(json!({
                        "pascalCase": pascal_case(name),
                        "node": get_node_typename(name),
                        "connection": get_connection_typename(name),
                        "edge": get_edge_typename(name),
                        "groupBy": get_group_by_connection_typename(name),
                    })))
                }
                "resolverOutputType" => {
                    let result = golden::get(input, "result");
                    Ok(Some(json!({
                        "isObjectRecord": is_object_record(result),
                        "isObjectRecordArray": is_object_record_array(result),
                        "isConnection": is_connection(result),
                        "isConnectionArray": is_connection_array(result),
                        "isGroupByConnection": is_group_by_connection(result),
                    })))
                }
                other => panic!("unknown function {other}"),
            };
            replayed += 1;
            let got_text = match &got {
                Ok(Some(v)) => serde_json::to_string(v).unwrap(),
                Ok(None) => "undefined".to_string(),
                Err(e) => format!(
                    "throws {} {:?} {:?}",
                    e.message(),
                    e.code(),
                    e.user_friendly_message()
                ),
            };
            let want_text = match (row.get("output"), row.get("throws")) {
                (Some(out), None) if golden::is_undefined(out) => "undefined".to_string(),
                (Some(out), None) => serde_json::to_string(&as_json(out)).unwrap(),
                (None, Some(t)) => format!(
                    "throws {} {:?} {:?}",
                    t["message"].as_str().unwrap(),
                    t["code"].as_str(),
                    t.get("userFriendlyMessage").and_then(|u| u.as_str())
                ),
                _ => panic!("row {index} has neither output nor throws"),
            };
            if got_text != want_text {
                failures.push(format!(
                    "row {index} {function}:\n  got  {got_text}\n  want {want_text}"
                ));
            }
        }
        assert!(
            failures.is_empty(),
            "{} of {} rows differ:\n{}",
            failures.len(),
            replayed,
            failures
                .iter()
                .take(6)
                .cloned()
                .collect::<Vec<_>>()
                .join("\n")
        );
        assert_eq!(replayed, 1103);
    }
}
