//! Q-050 `object_records_to_connection`: the GraphQL Connection built from fetched records.
//!
//! Ports
//! - `packages/twenty-server/src/engine/api/graphql/graphql-query-runner/helpers/object-records-to-graphql-connection.helper.ts`
//!   (`ObjectRecordsToGraphqlConnectionHelper`: `createConnection`, `extractAggregatedFieldsValues`, `processRecord`,
//!   `processCompositeField`, `formatFieldValue`) -> [`ObjectRecordsToConnection`];
//! - `packages/twenty-server/src/engine/api/common/utils/get-page-info.util.ts` (`getPageInfo`) ->
//!   [`ObjectRecordsToConnection::get_page_info`];
//! - `encodeCursor` of `packages/twenty-server/src/engine/api/graphql/graphql-query-runner/utils/cursors.util.ts`
//!   (leaf values picked from `orderByValuesFromScan ?? objectRecord`), on top of crm-port's `resolve_order_by_leaves`
//!   (Q-015, reached ONLY through [`cursor_leaves`]) and `crm_core::cursor::encode_cursor`;
//! - `getTargetObjectMetadataOrThrow` (`graphql-query-runner/utils/get-target-object-metadata.util.ts`) and
//!   `findFlatEntityByIdInFlatEntityMaps[OrThrow]` (`metadata-modules/flat-entity/utils/`), inline.
//!
//! No upstream spec exists: the contract is `eck/contract/js-golden/tail-record-connection.json`, produced by running
//! upstream's real helper (`tail-tools/gen_record_connection.js`).
//!
//! ## JS values in the JSON
//! Records are `serde_json::Value`s in the golden encoding (`eck/contract/js-golden/README.md`): a JS `Date` is the
//! object `{"$js":"Date","iso":"..."}`, an own property holding `undefined` is `{"$js":"undefined"}` (it reads like an
//! absent key, except that `Object.entries` of a composite value still sees it). In the RESULT, `undefined`
//! properties are omitted (what `JSON.stringify` writes), Dates that upstream leaves as `Date` objects stay tagged,
//! Dates of DATE / DATE_TIME fields and sub-fields become `toISOString()` strings, and a Date inside a cursor value is
//! written as its ISO string (what `JSON.stringify` does through `Date.prototype.toJSON`). A Date counts as a plain
//! object without properties (`isPlainObject` of twenty-shared, `utils/typeguard/isPlainObject.ts` line 3-4, is
//! `typeof value === 'object' && value !== null && !Array.isArray(value)`).
//!
//! ## Parameters that differ from upstream
//! - `objectIdByNameSingular` is [`TailMetadata::object_id_by_name_singular`] (built in object order, a later
//!   duplicate name wins - the golden generator builds upstream's the same way).
//! - `take` is forwarded by upstream but never read: not a parameter here.
//! - Aggregated values / selected aggregated fields: `None` is `undefined` (upstream's `= {}` / `= []` defaults
//!   apply), `Some(Value::Null)` is `null`, which upstream indexes without `?.` in places and so raises a JS
//!   `TypeError` ([`ConnectionError::TypeError`], message as Node prints it, pinned by golden rows).
//!
//! ## Subsets (declared)
//! - A record id used as a property key (`orderByValuesByRecordId?.[objectRecord.id]`,
//!   `objectRecordsAggregatedValues[parent.id]`) is converted with `String()`; a `Date` id is NOT converted like JS
//!   (`Date.prototype.toString` depends on the process time zone): its ISO string is used.
//! - Property reads on non-object bases (`'xyz'[0]`, `[7, 8].length`) are modelled for strings and arrays (index and
//!   `length`); other primitives have no properties.
//! - Field names and aggregate names that are array indices (`"0"`) keep JSON input order; JS would move an index key
//!   that is ADDED after string keys to the front. Only `processedObjectRecord` could do that (a field named `"0"`).

use crate::composite_type_definitions::composite_type_definition;
use crate::js::js_to_string;
use crate::port_errors::{
    GraphqlQueryRunnerException, GraphqlQueryRunnerExceptionCode, PortError, STANDARD_ERROR_MESSAGE,
};
use crate::port_metadata::{
    PortFieldMetadata, PortFieldSettings, PortObjectMetadata, RelationType,
};
use crate::query_constants::CONNECTION_MAX_DEPTH;
use crate::resolve_order_by_leaves::{
    check_if_leaf_can_carry_cursor_value, resolve_order_by_leaves, OrderByLeafKind,
    ResolveOrderByContext,
};
use crate::tail_metadata::{TailField, TailMetadata, TailObject};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine as _};
use crm_core::cursor::{decode_cursor, encode_cursor, CursorLeaf};
use crm_core::metadata::FieldType;
use serde_json::{Map, Value};
use std::collections::HashMap;

/// `FlatEntityMapsExceptionCode.ENTITY_NOT_FOUND`.
pub const ENTITY_NOT_FOUND: &str = "ENTITY_NOT_FOUND";
/// The message of `findFlatEntityByIdInFlatEntityMapsOrThrow` (`t\`Could not find flat entity in maps\``).
pub const ENTITY_NOT_FOUND_MESSAGE: &str = "Could not find flat entity in maps";

/// What the helper raises.
#[derive(Debug, Clone, PartialEq)]
pub enum ConnectionError {
    /// `GraphqlQueryRunnerException` (MAX_DEPTH_REACHED, RELATION_TARGET_OBJECT_METADATA_NOT_FOUND) and whatever
    /// `resolveOrderByLeaves` raises.
    Port(PortError),
    /// `FlatEntityMapsException` (`metadata-modules/flat-entity/exceptions/flat-entity-maps.exception.ts`): code
    /// ENTITY_NOT_FOUND, user-friendly message STANDARD_ERROR_MESSAGE.
    FlatEntityMaps { message: String, code: &'static str },
    /// A plain JS `Error` (composite type definition / sub-field not found).
    Error(String),
    /// A JS runtime `TypeError` (indexing `null`).
    TypeError(String),
}

impl ConnectionError {
    pub fn message(&self) -> &str {
        match self {
            ConnectionError::Port(e) => e.message(),
            ConnectionError::FlatEntityMaps { message, .. } => message,
            ConnectionError::Error(m) | ConnectionError::TypeError(m) => m,
        }
    }

    pub fn code(&self) -> Option<&str> {
        match self {
            ConnectionError::Port(e) => e.code(),
            ConnectionError::FlatEntityMaps { code, .. } => Some(code),
            ConnectionError::Error(_) | ConnectionError::TypeError(_) => None,
        }
    }

    pub fn user_friendly_message(&self) -> Option<&str> {
        match self {
            ConnectionError::Port(e) => e.user_friendly_message(),
            ConnectionError::FlatEntityMaps { .. } => Some(STANDARD_ERROR_MESSAGE),
            ConnectionError::Error(_) | ConnectionError::TypeError(_) => None,
        }
    }
}

impl From<PortError> for ConnectionError {
    fn from(error: PortError) -> Self {
        ConnectionError::Port(error)
    }
}

fn entity_not_found() -> ConnectionError {
    ConnectionError::FlatEntityMaps {
        message: ENTITY_NOT_FOUND_MESSAGE.to_string(),
        code: ENTITY_NOT_FOUND,
    }
}

// ---- JS value helpers over the tagged encoding ------------------------------------------------------------------

/// The `$js` tag of a tagged value.
pub(crate) fn js_tag(value: &Value) -> Option<&str> {
    value
        .as_object()
        .and_then(|o| o.get("$js"))
        .and_then(|t| t.as_str())
}

/// The ISO string of a tagged `Date`.
pub fn js_date_iso(value: &Value) -> Option<&str> {
    if js_tag(value) == Some("Date") {
        value.get("iso").and_then(|v| v.as_str())
    } else {
        None
    }
}

pub(crate) fn is_undefined_tag(value: &Value) -> bool {
    js_tag(value) == Some("undefined")
}

/// `None` for an absent key or an `undefined` value.
pub(crate) fn defined_or_none(value: Option<&Value>) -> Option<&Value> {
    value.filter(|v| !is_undefined_tag(v))
}

/// `isDefined` (twenty-shared `utils/validation/isDefined.ts`: not undefined and not null).
fn is_defined(value: Option<&Value>) -> bool {
    matches!(defined_or_none(value), Some(v) if !v.is_null())
}

/// `isPlainObject`: any object that is not an array; a `Date` is one, the `undefined` tag and the number tags
/// (`NaN`, ...) are not.
fn js_is_plain_object(value: &Value) -> bool {
    match js_tag(value) {
        None => value.is_object(),
        Some(tag) => tag == "Date" || tag == "Set",
    }
}

/// `base[key]` for an object record (a Date or a primitive has no own properties here; see the module doc).
fn js_get<'a>(base: &'a Value, key: &str) -> Option<&'a Value> {
    if js_tag(base).is_some() {
        return None;
    }
    defined_or_none(base.as_object().and_then(|o| o.get(key)))
}

/// `base[key]` for a non-nullish base, including string / array indices and `length` (owned: a string index makes
/// a new value).
pub(crate) fn js_member(base: &Value, key: &str) -> Option<Value> {
    if js_tag(base).is_some() {
        return None;
    }
    match base {
        Value::Object(map) => defined_or_none(map.get(key)).cloned(),
        Value::Array(items) => {
            if key == "length" {
                return Some(Value::from(items.len()));
            }
            array_index(key)
                .and_then(|i| items.get(i))
                .filter(|v| !is_undefined_tag(v))
                .cloned()
        }
        Value::String(text) => {
            let units: Vec<u16> = text.encode_utf16().collect();
            if key == "length" {
                return Some(Value::from(units.len()));
            }
            array_index(key)
                .and_then(|i| units.get(i))
                .map(|unit| Value::String(String::from_utf16_lossy(&[*unit])))
        }
        _ => None,
    }
}

/// A canonical array index (`"0"`, `"12"`, not `"01"`).
fn array_index(key: &str) -> Option<usize> {
    if key.is_empty() || (key.len() > 1 && key.starts_with('0')) {
        return None;
    }
    if !key.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    key.parse().ok()
}

/// `param[key]` where `param` had a `= {}` / `= []` default: `None` (undefined -> default) reads undefined, `null`
/// raises the TypeError Node raises.
fn member_of_param(base: Option<&Value>, key: &str) -> Result<Option<Value>, ConnectionError> {
    match defined_or_none(base) {
        None => Ok(None),
        Some(Value::Null) => Err(ConnectionError::TypeError(format!(
            "Cannot read properties of null (reading '{key}')"
        ))),
        Some(value) => Ok(js_member(value, key)),
    }
}

/// `base?.[key]`.
fn optional_member(base: Option<&Value>, key: &str) -> Option<Value> {
    match defined_or_none(base) {
        None | Some(Value::Null) => None,
        Some(value) => js_member(value, key),
    }
}

/// `String(value)` for a value used as a property key (`undefined` -> `"undefined"`).
fn js_property_key(value: Option<&Value>) -> String {
    match defined_or_none(value) {
        None => "undefined".to_string(),
        Some(v) => match js_date_iso(v) {
            Some(iso) => iso.to_string(),
            None => js_to_string(v),
        },
    }
}

/// The keys `Object.entries(value)` yields for `selectedAggregatedFields` (`None` = undefined -> the `[]` default).
fn object_entries_keys(value: Option<&Value>) -> Result<Vec<String>, ConnectionError> {
    match defined_or_none(value) {
        None => Ok(Vec::new()),
        Some(Value::Null) => Err(ConnectionError::TypeError(
            "Cannot convert undefined or null to object".to_string(),
        )),
        Some(v) if js_tag(v).is_some() => Ok(Vec::new()),
        Some(Value::Object(map)) => Ok(map.keys().cloned().collect()),
        Some(Value::Array(items)) => Ok((0..items.len()).map(|i| i.to_string()).collect()),
        Some(Value::String(text)) => Ok((0..text.encode_utf16().count())
            .map(|i| i.to_string())
            .collect()),
        Some(_) => Ok(Vec::new()),
    }
}

/// What `JSON.stringify` writes for a value (`None` = omitted, i.e. `undefined`): Dates become their ISO string,
/// `undefined` properties are dropped, `undefined` array items become `null`, `NaN` / `Infinity` become `null`.
pub fn stringify_value(value: &Value) -> Option<Value> {
    if let Some(tag) = js_tag(value) {
        return match tag {
            "undefined" | "function" => None,
            "Date" => js_date_iso(value).map(|iso| Value::String(iso.to_string())),
            "-0" => Some(Value::from(0)),
            "Set" => Some(Value::Object(Map::new())),
            _ => Some(Value::Null),
        };
    }
    match value {
        Value::Object(map) => Some(Value::Object(
            map.iter()
                .filter_map(|(k, v)| stringify_value(v).map(|v| (k.clone(), v)))
                .collect(),
        )),
        Value::Array(items) => Some(Value::Array(
            items
                .iter()
                .map(|v| stringify_value(v).unwrap_or(Value::Null))
                .collect(),
        )),
        other => Some(other.clone()),
    }
}

/// A value upstream hands through by reference, as JSON writes it: `undefined` properties dropped, `undefined`
/// array items `null`; tagged values (Dates) are kept.
pub(crate) fn output_clone(value: &Value) -> Value {
    if js_tag(value).is_some() {
        return value.clone();
    }
    match value {
        Value::Object(map) => Value::Object(
            map.iter()
                .filter(|(_, v)| !is_undefined_tag(v))
                .map(|(k, v)| (k.clone(), output_clone(v)))
                .collect(),
        ),
        Value::Array(items) => Value::Array(
            items
                .iter()
                .map(|v| {
                    if is_undefined_tag(v) {
                        Value::Null
                    } else {
                        output_clone(v)
                    }
                })
                .collect(),
        ),
        other => other.clone(),
    }
}

/// `formatFieldValue`: a `Date` of a DATE / DATE_TIME (sub-)field becomes `toISOString()`, everything else is kept.
fn format_field_value(value: &Value, field_type: &FieldType) -> Value {
    match field_type {
        FieldType::Date | FieldType::DateTime => match js_date_iso(value) {
            Some(iso) => Value::String(iso.to_string()),
            None => output_clone(value),
        },
        _ => output_clone(value),
    }
}

// ---- metadata adapters ------------------------------------------------------------------------------------------

fn port_field(field: &TailField) -> PortFieldMetadata {
    PortFieldMetadata {
        id: field.id.clone(),
        universal_identifier: field.universal_identifier.clone(),
        name: field.name.clone(),
        object_metadata_id: field.object_metadata_id.clone(),
        field_type: field.field_type.clone(),
        is_nullable: field.is_nullable,
        relation_target_object_metadata_id: field.relation_target_object_metadata_id.clone(),
        morph_id: field.morph_id.clone(),
        settings: PortFieldSettings {
            relation_type: field
                .relation_type
                .as_deref()
                .and_then(RelationType::from_code),
        },
    }
}

fn port_object(object: &TailObject) -> PortObjectMetadata {
    PortObjectMetadata {
        id: object.id.clone(),
        name_singular: object.name_singular.clone(),
        field_ids: object.field_ids.clone(),
    }
}

/// One cursor-carrying order-by leaf: its path and whether it is a relation leaf.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CursorLeafPath {
    pub path: Vec<String>,
    pub is_relation: bool,
}

/// `resolveOrderByLeaves({ orderBy, flatObjectMetadata, flatObjectMetadataMaps, flatFieldMetadataMaps })
/// .filter(checkIfLeafCanCarryCursorValue)` (lenient: `strictValidation` defaults to false upstream,
/// `resolve-order-by-leaves.utils.ts` line 193). The ONLY place this module touches `resolve_order_by_leaves`.
pub fn cursor_leaves(
    order: Option<&[Value]>,
    object: &PortObjectMetadata,
    field_by_id: &HashMap<String, PortFieldMetadata>,
    object_by_id: Option<&HashMap<String, PortObjectMetadata>>,
) -> Result<Vec<CursorLeafPath>, PortError> {
    let context = ResolveOrderByContext {
        object,
        field_by_id,
        object_by_id,
        assert_field_is_readable: None,
    };
    Ok(resolve_order_by_leaves(order, &context, false)?
        .iter()
        .filter(|leaf| check_if_leaf_can_carry_cursor_value(leaf))
        .map(|leaf| CursorLeafPath {
            path: leaf.path.clone(),
            is_relation: matches!(leaf.kind, OrderByLeafKind::Relation { .. }),
        })
        .collect())
}

/// `encodeCursorData({ ...orderByValues, id: objectRecord.id })` with an id that may be any JS value.
fn encode_with_id(leaves: &[CursorLeaf], id: Option<&Value>) -> String {
    if let Some(Value::String(id)) = id {
        return encode_cursor(leaves, id);
    }
    // crm-core's encoder takes a string id; for the rest, set (or drop, for undefined) the `id` key it wrote
    // (an existing key keeps its position, as in the JS spread).
    let encoded = encode_cursor(leaves, "");
    let Ok(mut object) = decode_cursor(&encoded) else {
        return encoded;
    };
    match id.and_then(stringify_value) {
        Some(value) => {
            object.insert("id".to_string(), value);
        }
        None => {
            object.shift_remove("id");
        }
    }
    URL_SAFE_NO_PAD.encode(Value::Object(object).to_string().as_bytes())
}

// ---- the helper -------------------------------------------------------------------------------------------------

/// The arguments of `createConnection`.
#[derive(Debug, Clone, Default)]
pub struct CreateConnectionArgs<'v> {
    pub object_records: &'v [Value],
    pub parent_object_record: Option<&'v Value>,
    pub object_records_aggregated_values: Option<&'v Value>,
    pub selected_aggregated_fields: Option<&'v Value>,
    pub object_name: &'v str,
    /// `totalCount: number | undefined` (`None` = undefined: the key is not written).
    pub total_count: Option<&'v Value>,
    pub order: Option<&'v [Value]>,
    pub has_next_page: bool,
    pub has_previous_page: bool,
    pub depth: u32,
    /// `OrderByValuesByRecordId`: record id -> the raw scanned order-by values.
    pub order_by_values_by_record_id: Option<&'v Value>,
}

/// The arguments of `processRecord`.
#[derive(Debug, Clone, Default)]
pub struct ProcessRecordArgs<'v> {
    pub object_record: &'v Value,
    pub object_name: &'v str,
    pub object_records_aggregated_values: Option<&'v Value>,
    pub selected_aggregated_fields: Option<&'v Value>,
    pub total_count: Option<&'v Value>,
    pub order: Option<&'v [Value]>,
    pub depth: u32,
}

/// `ObjectRecordsToGraphqlConnectionHelper` over the tail metadata view.
pub struct ObjectRecordsToConnection<'m> {
    metadata: &'m TailMetadata,
    port_fields: HashMap<String, PortFieldMetadata>,
    port_objects: HashMap<String, PortObjectMetadata>,
}

impl<'m> ObjectRecordsToConnection<'m> {
    pub fn new(metadata: &'m TailMetadata) -> Self {
        ObjectRecordsToConnection {
            metadata,
            port_fields: metadata
                .fields
                .iter()
                .map(|(id, f)| (id.clone(), port_field(f)))
                .collect(),
            port_objects: metadata
                .objects
                .iter()
                .map(|(id, o)| (id.clone(), port_object(o)))
                .collect(),
        }
    }

    /// `findFlatEntityByIdInFlatEntityMapsOrThrow({ flatEntityId: objectIdByNameSingular[name] })`.
    fn object_by_name(&self, name: &str) -> Result<&'m TailObject, ConnectionError> {
        self.metadata
            .object_by_name_singular(name)
            .ok_or_else(entity_not_found)
    }

    /// `encodeCursor({ objectRecord, order, flatObjectMetadata, flatObjectMetadataMaps, flatFieldMetadataMaps,
    /// orderByValuesFromScan })`.
    fn encode_record_cursor(
        &self,
        record: &Value,
        order: Option<&[Value]>,
        object: &PortObjectMetadata,
        with_object_maps: bool,
        order_by_values_from_scan: Option<&Value>,
    ) -> Result<String, ConnectionError> {
        // `orderByValuesFromScan ?? objectRecord`
        let source = match defined_or_none(order_by_values_from_scan) {
            Some(scan) if !scan.is_null() => scan,
            _ => record,
        };
        let leaves = cursor_leaves(
            order,
            object,
            &self.port_fields,
            with_object_maps.then_some(&self.port_objects),
        )?;
        let mut cursor_leaves = Vec::with_capacity(leaves.len());
        for leaf in leaves {
            let Some((root, nested)) = leaf.path.split_first() else {
                continue;
            };
            let mut value = js_get(source, root);
            for key in nested {
                if matches!(value, Some(Value::Null)) {
                    break;
                }
                value = match value {
                    Some(v) if js_is_plain_object(v) => js_get(v, key),
                    _ => None,
                };
            }
            if leaf.is_relation && value.is_none() {
                continue;
            }
            cursor_leaves.push(CursorLeaf {
                path: leaf.path,
                value: value.and_then(stringify_value),
            });
        }
        Ok(encode_with_id(&cursor_leaves, js_get(record, "id")))
    }

    /// `createConnection`. The result is the Connection object as upstream builds it (`...aggregatedFieldsValues,
    /// edges, pageInfo, totalCount`), with `undefined` members omitted.
    pub fn create_connection(
        &self,
        args: &CreateConnectionArgs<'_>,
    ) -> Result<Value, ConnectionError> {
        let object = self.object_by_name(args.object_name)?;
        let object_view = port_object(object);

        let mut edges = Vec::with_capacity(args.object_records.len());
        for record in args.object_records {
            let node = self.process_record(&ProcessRecordArgs {
                object_record: record,
                object_name: args.object_name,
                object_records_aggregated_values: args.object_records_aggregated_values,
                selected_aggregated_fields: args.selected_aggregated_fields,
                total_count: args.total_count,
                order: args.order,
                depth: args.depth,
            })?;
            let scan = optional_member(
                args.order_by_values_by_record_id,
                &js_property_key(js_get(record, "id")),
            );
            let cursor =
                self.encode_record_cursor(record, args.order, &object_view, true, scan.as_ref())?;
            let mut edge = Map::new();
            edge.insert("node".to_string(), node);
            edge.insert("cursor".to_string(), Value::String(cursor));
            edges.push(Value::Object(edge));
        }

        // objectRecordsAggregatedValues: parentObjectRecord ? values[parent.id] : values
        let aggregated_source = match args.parent_object_record {
            Some(parent) => member_of_param(
                args.object_records_aggregated_values,
                &js_property_key(js_get(parent, "id")),
            )?,
            // the `= {}` default reads like an empty object
            None => Some(
                defined_or_none(args.object_records_aggregated_values)
                    .cloned()
                    .unwrap_or_else(|| Value::Object(Map::new())),
            ),
        };

        let mut connection = Map::new();
        // extractAggregatedFieldsValues
        if let Some(source) = aggregated_source.filter(|v| !v.is_null()) {
            for name in object_entries_keys(args.selected_aggregated_fields)? {
                if let Some(value) = js_member(&source, &name).filter(|v| !v.is_null()) {
                    connection.insert(name, output_clone(&value));
                }
            }
        }

        let start_cursor = edges.first().and_then(|e| e.get("cursor")).cloned();
        let end_cursor = edges.last().and_then(|e| e.get("cursor")).cloned();
        connection.insert("edges".to_string(), Value::Array(edges));
        let mut page_info = Map::new();
        page_info.insert("hasNextPage".to_string(), Value::Bool(args.has_next_page));
        page_info.insert(
            "hasPreviousPage".to_string(),
            Value::Bool(args.has_previous_page),
        );
        if let Some(cursor) = start_cursor {
            page_info.insert("startCursor".to_string(), cursor);
        }
        if let Some(cursor) = end_cursor {
            page_info.insert("endCursor".to_string(), cursor);
        }
        connection.insert("pageInfo".to_string(), Value::Object(page_info));
        match defined_or_none(args.total_count) {
            Some(total) => {
                connection.insert("totalCount".to_string(), output_clone(total));
            }
            // `totalCount: undefined` overwrites an aggregated `totalCount`: the key stays, JSON omits it
            None => {
                connection.shift_remove("totalCount");
            }
        }
        Ok(Value::Object(connection))
    }

    /// `processRecord`.
    pub fn process_record(&self, args: &ProcessRecordArgs<'_>) -> Result<Value, ConnectionError> {
        if args.depth >= CONNECTION_MAX_DEPTH {
            return Err(
                PortError::GraphqlQueryRunner(GraphqlQueryRunnerException::new(
                    format!("Maximum depth of {CONNECTION_MAX_DEPTH} reached"),
                    GraphqlQueryRunnerExceptionCode::MaxDepthReached,
                    STANDARD_ERROR_MESSAGE,
                ))
                .into(),
            );
        }
        let object = self.object_by_name(args.object_name)?;
        let record = args.object_record;
        let mut processed = Map::new();

        for field_id in &object.field_ids {
            let field = self
                .metadata
                .field_or_none(field_id)
                .ok_or_else(entity_not_found)?;

            if field.is_composite() {
                let value = js_get(record, &field.name);
                let Some(value) = value.filter(|v| !v.is_null()) else {
                    continue;
                };
                processed.insert(
                    field.name.clone(),
                    self.process_composite_field(field, value)?,
                );
                continue;
            }

            if field.is_morph_or_relation() {
                let Some(target) = field
                    .relation_target_object_metadata_id
                    .as_deref()
                    .and_then(|id| self.metadata.object_or_none(id))
                else {
                    continue;
                };
                let name_with_id = format!("{}Id", field.name);
                if let Some(join) = js_get(record, &name_with_id).filter(|v| !v.is_null()) {
                    processed.insert(name_with_id, output_clone(join));
                }
                let is_to_many =
                    field.relation_type.as_deref() == Some(RelationType::OneToMany.as_str());
                let raw = js_get(record, &field.name);
                let empty = Value::Array(Vec::new());
                let value = if !is_defined(raw) && is_to_many {
                    Some(&empty)
                } else {
                    raw
                };
                let Some(value) = value.filter(|v| !v.is_null()) else {
                    continue;
                };

                if let Value::Array(items) = value {
                    let aggregated =
                        member_of_param(args.object_records_aggregated_values, &field.name)?;
                    let selected = member_of_param(args.selected_aggregated_fields, &field.name)?;
                    // values[field]?.[record.id]?.totalCount ?? objectValue.length
                    let total = optional_member(
                        optional_member(
                            aggregated.as_ref(),
                            &js_property_key(js_get(record, "id")),
                        )
                        .as_ref(),
                        "totalCount",
                    )
                    .filter(|v| !v.is_null())
                    .unwrap_or_else(|| Value::from(items.len()));
                    let nested = self.create_connection(&CreateConnectionArgs {
                        object_records: items,
                        parent_object_record: Some(record),
                        object_records_aggregated_values: aggregated.as_ref(),
                        selected_aggregated_fields: selected.as_ref(),
                        object_name: &target.name_singular,
                        total_count: Some(&total),
                        order: args.order,
                        has_next_page: false,
                        has_previous_page: false,
                        depth: args.depth + 1,
                        order_by_values_by_record_id: None,
                    })?;
                    processed.insert(field.name.clone(), nested);
                } else if js_is_plain_object(value) {
                    let target = self.target_object_metadata_or_throw(field)?;
                    let aggregated =
                        member_of_param(args.object_records_aggregated_values, &field.name)?;
                    let selected = member_of_param(args.selected_aggregated_fields, &field.name)?;
                    let nested = self.process_record(&ProcessRecordArgs {
                        object_record: value,
                        object_name: &target.name_singular,
                        object_records_aggregated_values: aggregated.as_ref(),
                        selected_aggregated_fields: selected.as_ref(),
                        total_count: args.total_count,
                        order: args.order,
                        depth: args.depth + 1,
                    })?;
                    processed.insert(field.name.clone(), nested);
                }
                continue;
            }

            let Some(value) = js_get(record, &field.name).filter(|v| !v.is_null()) else {
                continue;
            };
            processed.insert(
                field.name.clone(),
                format_field_value(value, &field.field_type),
            );
        }

        Ok(Value::Object(processed))
    }

    /// `getTargetObjectMetadataOrThrow`.
    fn target_object_metadata_or_throw(
        &self,
        field: &TailField,
    ) -> Result<&'m TailObject, ConnectionError> {
        let not_found = |message: String| {
            ConnectionError::Port(PortError::GraphqlQueryRunner(
                GraphqlQueryRunnerException::new(
                    message,
                    GraphqlQueryRunnerExceptionCode::RelationTargetObjectMetadataNotFound,
                    STANDARD_ERROR_MESSAGE,
                ),
            ))
        };
        let Some(target_id) = field
            .relation_target_object_metadata_id
            .as_deref()
            .filter(|id| !id.is_empty())
        else {
            return Err(not_found(format!(
                "Relation target object metadata id not found for field {}",
                field.name
            )));
        };
        self.metadata.object_or_none(target_id).ok_or_else(|| {
            not_found(format!(
                "Target object metadata not found for field {}",
                field.name
            ))
        })
    }

    /// `processCompositeField`: `Object.entries(fieldValue)` shaped sub-field by sub-field.
    fn process_composite_field(
        &self,
        field: &TailField,
        value: &Value,
    ) -> Result<Value, ConnectionError> {
        let type_name = field.field_type.as_upstream();
        let definition = composite_type_definition(&field.field_type).ok_or_else(|| {
            ConnectionError::Error(format!(
                "Composite type definition not found for type: {type_name}"
            ))
        })?;
        let sub_field_not_found = || {
            ConnectionError::Error(format!(
                "Sub field metadata not found for composite type: {type_name}"
            ))
        };

        let mut shaped = Map::new();
        match value {
            Value::Object(_) if js_tag(value).is_some() => {}
            Value::Object(entries) => {
                for (key, sub_value) in entries {
                    if key == "__typename" {
                        continue;
                    }
                    let property = definition
                        .properties
                        .iter()
                        .find(|p| p.name == key)
                        .ok_or_else(sub_field_not_found)?;
                    // `acc[key] = undefined` is written by JSON as nothing
                    if let Some(sub_value) = defined_or_none(Some(sub_value)) {
                        shaped.insert(
                            key.clone(),
                            format_field_value(sub_value, &property.field_type),
                        );
                    }
                }
            }
            // `Object.entries` of a non-empty array or string yields index keys ("0"), never a sub-field name
            Value::Array(items) if !items.is_empty() => return Err(sub_field_not_found()),
            Value::String(text) if !text.is_empty() => return Err(sub_field_not_found()),
            _ => {}
        }
        Ok(Value::Object(shaped))
    }

    /// `getPageInfo({ records, orderBy, pageInfo, flatObjectMetadata, flatObjectMetadataMaps, flatFieldMetadataMaps,
    /// orderByValuesByRecordId })`: `{ startCursor, endCursor, ...pageInfo }` (`null` cursors for no records).
    /// `with_object_maps = false` is upstream's `flatObjectMetadataMaps: undefined`.
    pub fn get_page_info(
        &self,
        records: &[Value],
        order_by: Option<&[Value]>,
        page_info: &Map<String, Value>,
        flat_object_metadata: &TailObject,
        with_object_maps: bool,
        order_by_values_by_record_id: Option<&Value>,
    ) -> Result<Value, ConnectionError> {
        let object_view = port_object(flat_object_metadata);
        let encode = |record: &Value| {
            let scan = optional_member(
                order_by_values_by_record_id,
                &js_property_key(js_get(record, "id")),
            );
            self.encode_record_cursor(
                record,
                order_by,
                &object_view,
                with_object_maps,
                scan.as_ref(),
            )
            .map(Value::String)
        };
        let start = match records.first() {
            Some(record) => encode(record)?,
            None => Value::Null,
        };
        let end = match records.last() {
            Some(record) => encode(record)?,
            None => Value::Null,
        };
        let mut out = Map::new();
        out.insert("startCursor".to_string(), start);
        out.insert("endCursor".to_string(), end);
        for (key, value) in page_info {
            if is_undefined_tag(value) {
                out.shift_remove(key);
            } else {
                out.insert(key.clone(), output_clone(value));
            }
        }
        Ok(Value::Object(out))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::composite_type_definitions::composite_type_definition;
    use crate::tail_support::golden;
    use serde_json::json;

    fn fixture() -> TailMetadata {
        let objects = vec![
            json!({"id":"p","nameSingular":"person","fieldIds":["p-id","p-name","p-born","p-company","p-pets","p-data"]}),
            json!({"id":"c","nameSingular":"company","fieldIds":["c-id","c-name","c-people"]}),
        ];
        let fields = vec![
            json!({"id":"p-id","name":"id","type":"UUID","objectMetadataId":"p"}),
            json!({"id":"p-name","name":"name","type":"FULL_NAME","objectMetadataId":"p"}),
            json!({"id":"p-born","name":"bornAt","type":"DATE_TIME","objectMetadataId":"p"}),
            json!({"id":"p-company","name":"company","type":"RELATION","objectMetadataId":"p","relationTargetObjectMetadataId":"c","settings":{"relationType":"MANY_TO_ONE"}}),
            json!({"id":"p-pets","name":"pets","type":"RELATION","objectMetadataId":"p","relationTargetObjectMetadataId":"c","settings":{"relationType":"ONE_TO_MANY"}}),
            json!({"id":"p-data","name":"data","type":"RAW_JSON","objectMetadataId":"p"}),
            json!({"id":"c-id","name":"id","type":"UUID","objectMetadataId":"c"}),
            json!({"id":"c-name","name":"name","type":"TEXT","objectMetadataId":"c"}),
            json!({"id":"c-people","name":"people","type":"RELATION","objectMetadataId":"c","relationTargetObjectMetadataId":"p","settings":{"relationType":"ONE_TO_MANY"}}),
        ];
        TailMetadata::from_flat(&objects, &fields)
    }

    fn decode(cursor: &Value) -> Value {
        Value::Object(decode_cursor(cursor.as_str().unwrap()).unwrap())
    }

    #[test]
    fn empty_connection_has_no_cursors_and_no_total_when_undefined() {
        let metadata = fixture();
        let helper = ObjectRecordsToConnection::new(&metadata);
        let out = helper
            .create_connection(&CreateConnectionArgs {
                object_name: "person",
                ..Default::default()
            })
            .unwrap();
        assert_eq!(
            out.to_string(),
            r#"{"edges":[],"pageInfo":{"hasNextPage":false,"hasPreviousPage":false}}"#
        );
    }

    #[test]
    fn dates_formatted_only_for_date_fields_and_cursor_uses_iso() {
        let metadata = fixture();
        let helper = ObjectRecordsToConnection::new(&metadata);
        let date = json!({"$js":"Date","iso":"2020-02-29T23:59:59.999Z"});
        let records = vec![json!({"id":"a","bornAt":date,"data":{"at":date}})];
        let order = vec![json!({"bornAt":"AscNullsFirst"})];
        let out = helper
            .create_connection(&CreateConnectionArgs {
                object_records: &records,
                object_name: "person",
                order: Some(&order),
                total_count: Some(&json!(1)),
                ..Default::default()
            })
            .unwrap();
        let node = &out["edges"][0]["node"];
        assert_eq!(node["bornAt"], json!("2020-02-29T23:59:59.999Z"));
        assert_eq!(node["data"]["at"], date);
        assert_eq!(
            decode(&out["edges"][0]["cursor"]),
            json!({"bornAt":"2020-02-29T23:59:59.999Z","id":"a"})
        );
        assert_eq!(out["pageInfo"]["startCursor"], out["pageInfo"]["endCursor"]);
        assert_eq!(out["totalCount"], json!(1));
    }

    #[test]
    fn to_many_absent_becomes_empty_connection_and_depth_limit_raises() {
        let metadata = fixture();
        let helper = ObjectRecordsToConnection::new(&metadata);
        let record = json!({"id":"a"});
        let out = helper
            .process_record(&ProcessRecordArgs {
                object_record: &record,
                object_name: "person",
                ..Default::default()
            })
            .unwrap();
        assert_eq!(out["pets"]["totalCount"], json!(0));
        assert_eq!(out["pets"]["edges"], json!([]));
        let error = helper
            .process_record(&ProcessRecordArgs {
                object_record: &record,
                object_name: "person",
                depth: 5,
                ..Default::default()
            })
            .unwrap_err();
        assert_eq!(error.message(), "Maximum depth of 5 reached");
        assert_eq!(error.code(), Some("MAX_DEPTH_REACHED"));
    }

    #[test]
    fn unknown_composite_key_and_unknown_object_raise() {
        let metadata = fixture();
        let helper = ObjectRecordsToConnection::new(&metadata);
        let record = json!({"name":{"firstName":"A","middle":{"$js":"undefined"}}});
        let error = helper
            .process_record(&ProcessRecordArgs {
                object_record: &record,
                object_name: "person",
                ..Default::default()
            })
            .unwrap_err();
        assert_eq!(
            error.message(),
            "Sub field metadata not found for composite type: FULL_NAME"
        );
        let error = helper
            .process_record(&ProcessRecordArgs {
                object_record: &record,
                object_name: "nobody",
                ..Default::default()
            })
            .unwrap_err();
        assert_eq!(error.code(), Some(ENTITY_NOT_FOUND));
    }

    #[test]
    fn cursor_id_that_is_not_a_string() {
        assert_eq!(
            Value::Object(decode_cursor(&encode_with_id(&[], Some(&json!(5)))).unwrap()),
            json!({"id":5})
        );
        assert_eq!(
            Value::Object(decode_cursor(&encode_with_id(&[], None)).unwrap()),
            json!({})
        );
    }

    #[test]
    fn js_member_on_primitives() {
        assert_eq!(js_member(&json!("xyz"), "0"), Some(json!("x")));
        assert_eq!(js_member(&json!("xyz"), "length"), Some(json!(3)));
        assert_eq!(js_member(&json!([7, 8]), "1"), Some(json!(8)));
        assert_eq!(js_member(&json!([7, 8]), "01"), None);
        assert_eq!(js_member(&json!(5), "0"), None);
    }

    fn golden_metadata(doc: &Value, fixture: &str) -> TailMetadata {
        let f = &doc["fixtures"][fixture];
        TailMetadata::from_flat(
            f["flatObjectMetadatas"].as_array().unwrap(),
            f["flatFieldMetadatas"].as_array().unwrap(),
        )
    }

    fn order_of<'a>(input: &'a Value, key: &str) -> Option<&'a [Value]> {
        golden::get(input, key)
            .and_then(|v| v.as_array())
            .map(Vec::as_slice)
    }

    fn depth_of(input: &Value) -> u32 {
        golden::get(input, "depth").map_or(0, |d| d.as_u64().unwrap() as u32)
    }

    #[test]
    fn golden_tail_record_connection() {
        let text = include_str!("../../../contract/js-golden/tail-record-connection.json");
        let doc: Value = serde_json::from_str(text).unwrap();
        let rows = golden::rows(text);
        let main = golden_metadata(&doc, "main");
        let broken = golden_metadata(&doc, "broken");
        let (mut replayed, mut failures) = (0usize, Vec::new());
        for (index, row) in rows.iter().enumerate() {
            let input = &row["input"];
            let function = row["function"].as_str().unwrap();
            let metadata = match row["fixture"].as_str() {
                Some("broken") => &broken,
                _ => &main,
            };
            let helper = ObjectRecordsToConnection::new(metadata);
            let got: Result<Value, ConnectionError> = match function {
                "createConnection" => helper.create_connection(&CreateConnectionArgs {
                    object_records: input["objectRecords"].as_array().unwrap(),
                    parent_object_record: golden::get(input, "parentObjectRecord"),
                    object_records_aggregated_values: golden::get(
                        input,
                        "objectRecordsAggregatedValues",
                    ),
                    selected_aggregated_fields: golden::get(input, "selectedAggregatedFields"),
                    object_name: input["objectName"].as_str().unwrap(),
                    total_count: golden::get(input, "totalCount"),
                    order: order_of(input, "order"),
                    has_next_page: input["hasNextPage"].as_bool().unwrap(),
                    has_previous_page: input["hasPreviousPage"].as_bool().unwrap(),
                    depth: depth_of(input),
                    order_by_values_by_record_id: golden::get(input, "orderByValuesByRecordId"),
                }),
                "processRecord" => helper.process_record(&ProcessRecordArgs {
                    object_record: &input["objectRecord"],
                    object_name: input["objectName"].as_str().unwrap(),
                    object_records_aggregated_values: golden::get(
                        input,
                        "objectRecordsAggregatedValues",
                    ),
                    selected_aggregated_fields: golden::get(input, "selectedAggregatedFields"),
                    total_count: golden::get(input, "totalCount"),
                    order: order_of(input, "order"),
                    depth: depth_of(input),
                }),
                "getPageInfo" => {
                    let object = metadata
                        .object_by_name_singular(input["objectName"].as_str().unwrap())
                        .unwrap();
                    helper.get_page_info(
                        input["records"].as_array().unwrap(),
                        order_of(input, "orderBy"),
                        input["pageInfo"].as_object().unwrap(),
                        object,
                        input["withObjectMaps"].as_bool().unwrap(),
                        golden::get(input, "orderByValuesByRecordId"),
                    )
                }
                "compositeTypeDefinitions" => {
                    let field_type = FieldType::from_upstream(input["type"].as_str().unwrap());
                    Ok(composite_type_definition(&field_type).map_or(
                        json!({"$js":"undefined"}),
                        |d| {
                            crate::golden::without_new_parts(&Value::Array(
                                d.properties
                                    .iter()
                                    .map(|p| json!({"name": p.name, "type": p.field_type.as_upstream()}))
                                    .collect(),
                            ))
                        },
                    ))
                }
                other => panic!("unknown function {other}"),
            };
            replayed += 1;
            let ok = match (&got, row.get("output"), row.get("throws")) {
                (Ok(value), Some(expected), None) => {
                    let expected = if golden::is_undefined(expected) {
                        expected.clone()
                    } else {
                        golden::strip_undefined(expected)
                    };
                    // serialised strings: key order is part of the contract (Map equality ignores it)
                    serde_json::to_string(value).unwrap()
                        == serde_json::to_string(&expected).unwrap()
                }
                (Err(error), None, Some(throws)) => {
                    error.message() == throws["message"].as_str().unwrap()
                        && error.code() == throws["code"].as_str()
                        && throws
                            .get("userFriendlyMessage")
                            .is_none_or(|u| error.user_friendly_message() == u.as_str())
                }
                _ => false,
            };
            if !ok {
                let got_text = match &got {
                    Ok(v) => v.to_string(),
                    Err(e) => format!("throws {} {:?}", e.message(), e.code()),
                };
                let want_text = match row.get("output") {
                    Some(v) => golden::strip_undefined(v).to_string(),
                    None => row["throws"].to_string(),
                };
                let at = got_text
                    .chars()
                    .zip(want_text.chars())
                    .take_while(|(a, b)| a == b)
                    .count();
                let around = |s: &str| {
                    s.chars()
                        .skip(at.saturating_sub(60))
                        .take(160)
                        .collect::<String>()
                };
                failures.push(format!(
                    "row {index} {function} at char {at}:\n  got  {}\n  want {}",
                    around(&got_text),
                    around(&want_text)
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
                .take(8)
                .cloned()
                .collect::<Vec<_>>()
                .join("\n")
        );
        assert_eq!(replayed, 710);
    }
}
