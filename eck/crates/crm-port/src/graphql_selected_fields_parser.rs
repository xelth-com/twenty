//! Q-047 `graphql_selected_fields_parser`: turns the resolver's selected-fields map (Q-045) into what the query must
//! fetch.
//!
//! Ports (all under `packages/twenty-server/src/engine/api/graphql/graphql-query-runner/graphql-query-parsers/graphql-query-selected-fields/`):
//!
//! - `graphql-selected-fields.parser.ts` -> [`GraphqlQuerySelectedFieldsParser`] (`parse`, `parseRecordFields`,
//!   `parseConnectionField`, `isRootConnection`, `parseCompositeField`)
//! - `graphql-selected-fields-relation.parser.ts` -> `parse_relation_field`, `resolve_query_args`
//! - `graphql-selected-fields-aggregate.parser.ts` -> `parse_aggregates`
//!
//! Three collaborators are taken through [`SelectedFieldsHooks`] (one trait instead of three closures):
//! `getAvailableAggregationsFromObjectFields` (Q-029), `extractNestedRelationQueryArgs` (Q-027, which itself calls
//! `OrderByArgProcessorService`) and `FilterArgProcessorService.process` (Q-035). [`RealHooks`] wires the three real
//! ports (`available_aggregations`, `nested_relation_query_args`, `filter_arg_processor`); the first golden test
//! replays the recorded calls of the real collaborators through a recording implementation (it pins the ORDER and the
//! arguments of every call), the second replays the same rows through [`RealHooks`], the third replays rows made
//! with the real classes only (`selected-fields-parser-real.json`). They are called in upstream's order: a relation's
//! nested selection is parsed first, then its arguments are extracted and the filter processed (so a malformed nested
//! argument fails while parsing, before any write).
//!
//! Metadata is the tail view (`tail_metadata.rs`). The selected-fields value is JSON, read with JS property semantics:
//! reading a property of `undefined` / `null` is upstream's `TypeError` (reproduced with V8's message), reading one of
//! any other non-object gives `undefined`; `Object.keys` of a string gives its UTF-16 indices. A selected name that is
//! an `Object.prototype` member (`constructor`, `toString`, ...) is answered by upstream's plain `availableAggregations`
//! object with a FUNCTION, which the aggregate parser stores (`__proto__` sets a prototype instead and leaves no
//! key): [`function_value`] stands for that function in the JSON accumulator (`{"$js": "function"}`, the golden
//! encoding). Not modelled: array index / `length` lookups (no field is named so).

use crate::available_aggregations::{
    get_available_aggregations_from_object_fields, AggregationField, AggregationInputField,
};
use crate::filter_arg_processor::{process_filter, FilterMaps};
use crate::js::JsValue;
use crate::nested_relation_query_args::extract_nested_relation_query_args;
use serde_json::{Map, Value};

use crate::composite_type_definitions::composite_type_definition;
use crate::graphql_ast_helpers::GqlError;
use crate::query_constants::default_id_order_by_tiebreaker;
use crate::shared_basics::{capitalize, is_plain_object};
use crate::tail_metadata::{TailField, TailMetadata, TailObject};
use crm_core::metadata::FieldType;

/// `GraphqlQuerySelectedFieldsResult`.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct GraphqlQuerySelectedFieldsResult {
    pub select: Map<String, Value>,
    pub relations: Map<String, Value>,
    pub aggregate: Map<String, Value>,
    pub relation_fields_count: u64,
    pub has_at_least_two_nested_one_to_many_relations: bool,
    /// `NestedRelationQueryArgsByFieldName`: per relation `{filter?, orderBy?, first?, nestedRelationQueryArgsByFieldName}`
    /// (upstream's `undefined` members are left out).
    pub nested_relation_query_args_by_field_name: Map<String, Value>,
}

impl GraphqlQuerySelectedFieldsResult {
    /// The accumulator as upstream's object, keys in upstream's order.
    pub fn to_json(&self) -> Value {
        let mut out = Map::new();
        out.insert("select".into(), Value::Object(self.select.clone()));
        out.insert("relations".into(), Value::Object(self.relations.clone()));
        out.insert("aggregate".into(), Value::Object(self.aggregate.clone()));
        out.insert(
            "relationFieldsCount".into(),
            Value::from(self.relation_fields_count),
        );
        out.insert(
            "hasAtLeastTwoNestedOneToManyRelations".into(),
            Value::Bool(self.has_at_least_two_nested_one_to_many_relations),
        );
        out.insert(
            "nestedRelationQueryArgsByFieldName".into(),
            Value::Object(self.nested_relation_query_args_by_field_name.clone()),
        );
        Value::Object(out)
    }
}

/// What `extractNestedRelationQueryArgs` returns (`None` = `undefined`).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ExtractedNestedRelationQueryArgs {
    pub filter: Option<Value>,
    pub order_by: Option<Value>,
    pub first: Option<Value>,
}

/// The collaborators this item does not port (see the module doc).
pub trait SelectedFieldsHooks {
    /// `getAvailableAggregationsFromObjectFields(fields)` (Q-029): aggregation name -> `AggregationField` as JSON.
    fn available_aggregations(
        &self,
        object: &TailObject,
        fields: &[&TailField],
    ) -> Map<String, Value>;
    /// `extractNestedRelationQueryArgs(graphqlArguments)` (Q-027).
    fn extract_nested_relation_query_args(
        &self,
        arguments: &Map<String, Value>,
    ) -> Result<ExtractedNestedRelationQueryArgs, GqlError>;
    /// `new FilterArgProcessorService().process({ filter, flatObjectMetadata, flatObjectMetadataMaps,
    /// flatFieldMetadataMaps })` (Q-035); `None` = `undefined`.
    fn process_filter(
        &self,
        filter: Option<&Value>,
        object: &TailObject,
        metadata: &TailMetadata,
    ) -> Result<Option<Value>, GqlError>;
}

/// The members of `Object.prototype` that are functions: `availableAggregations[name]` answers one of them for a name
/// that is not an own key (`__proto__` is an accessor answering an object, and assigning it sets a prototype).
const OBJECT_PROTOTYPE_FUNCTIONS: [&str; 11] = [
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
    "toLocaleString",
];

fn is_object_prototype_function(name: &str) -> bool {
    OBJECT_PROTOTYPE_FUNCTIONS.contains(&name)
}

/// The golden / JSON encoding of a JS function value (`{"$js": "function"}`).
pub fn function_value() -> Value {
    let mut tag = Map::new();
    tag.insert("$js".to_string(), Value::String("function".to_string()));
    Value::Object(tag)
}

/// An `AggregationField` as the JSON the accumulator holds (`type` is the GraphQL scalar's name, members that are
/// `undefined` upstream are left out; key order as upstream builds the object).
pub fn aggregation_field_json(value: &AggregationField) -> Value {
    let mut object = Map::new();
    let sub_fields = value
        .from_sub_fields
        .as_ref()
        .map(|sub_fields| Value::Array(sub_fields.iter().cloned().map(Value::String).collect()));
    let from_field_type = Value::String(value.from_field_type.as_upstream().to_string());
    object.insert(
        "type".into(),
        Value::String(value.scalar.graphql_name().to_string()),
    );
    object.insert(
        "description".into(),
        Value::String(value.description.clone()),
    );
    object.insert("fromField".into(), Value::String(value.from_field.clone()));
    match &value.sub_field_for_numeric_operation {
        // the composite min / max / sum / avg aggregates list `fromSubFields`, `subFieldForNumericOperation`, then
        // `fromFieldType` (get-available-aggregations-from-object-fields.util.ts)
        Some(sub_field) => {
            object.extend(sub_fields.map(|sub_fields| ("fromSubFields".to_string(), sub_fields)));
            object.insert(
                "subFieldForNumericOperation".into(),
                Value::String(sub_field.clone()),
            );
            object.insert("fromFieldType".into(), from_field_type);
        }
        // every other aggregate lists `fromFieldType` before `fromSubFields`
        None => {
            object.insert("fromFieldType".into(), from_field_type);
            object.extend(sub_fields.map(|sub_fields| ("fromSubFields".to_string(), sub_fields)));
        }
    }
    object.insert(
        "aggregateOperation".into(),
        Value::String(value.aggregate_operation.as_str().to_string()),
    );
    Value::Object(object)
}

/// The three real collaborators: Q-029 `getAvailableAggregationsFromObjectFields`, Q-027
/// `extractNestedRelationQueryArgs` and Q-035 `FilterArgProcessorService.process`.
#[derive(Debug, Clone, Copy, Default)]
pub struct RealHooks;

impl SelectedFieldsHooks for RealHooks {
    fn available_aggregations(
        &self,
        _object: &TailObject,
        fields: &[&TailField],
    ) -> Map<String, Value> {
        let input: Vec<AggregationInputField> = fields
            .iter()
            .map(|field| AggregationInputField {
                name: field.name.clone(),
                field_type: field.field_type.clone(),
            })
            .collect();
        get_available_aggregations_from_object_fields(&input)
            .entries()
            .iter()
            .map(|(key, value)| (key.clone(), aggregation_field_json(value)))
            .collect()
    }

    fn extract_nested_relation_query_args(
        &self,
        arguments: &Map<String, Value>,
    ) -> Result<ExtractedNestedRelationQueryArgs, GqlError> {
        let pairs: Vec<(String, JsValue<'_>)> = arguments
            .iter()
            .map(|(name, value)| (name.clone(), JsValue::from(value)))
            .collect();
        let extracted = extract_nested_relation_query_args(&pairs)?;
        Ok(ExtractedNestedRelationQueryArgs {
            filter: extracted.filter,
            order_by: extracted.order_by,
            first: extracted
                .first
                .map(|first| JsValue::Number(first).to_json()),
        })
    }

    fn process_filter(
        &self,
        filter: Option<&Value>,
        object: &TailObject,
        metadata: &TailMetadata,
    ) -> Result<Option<Value>, GqlError> {
        process_filter(filter, object, &FilterMaps::of(metadata))
    }
}

/// `isCompositeFieldMetadataType` (field-metadata/utils/is-composite-field-metadata-type.util.ts): the eight types.
fn is_composite_field_metadata_type(field_type: &str) -> bool {
    matches!(
        field_type,
        "CURRENCY"
            | "FULL_NAME"
            | "ADDRESS"
            | "LINKS"
            | "ACTOR"
            | "EMAILS"
            | "PHONES"
            | "RICH_TEXT"
    )
}

fn field_type_text(field: &TailField) -> &str {
    field
        .attribute("type")
        .and_then(Value::as_str)
        .unwrap_or("")
}

/// `isDefined` (twenty-shared/src/utils/validation/isDefined.ts: `value !== null && value !== undefined`).
fn is_defined(value: Option<&Value>) -> bool {
    value.is_some_and(|v| !v.is_null())
}

fn js_type_name(value: Option<&Value>) -> &'static str {
    match value {
        None => "undefined",
        Some(_) => "null",
    }
}

/// `value[key]` with JS semantics for the JSON domain: `undefined` / `null` throw V8's TypeError, other non-objects
/// (and arrays, for non-index keys) give `undefined`.
fn js_get<'v>(value: Option<&'v Value>, key: &str) -> Result<Option<&'v Value>, GqlError> {
    match value {
        None | Some(Value::Null) => Err(GqlError::Type(format!(
            "Cannot read properties of {} (reading '{key}')",
            js_type_name(value)
        ))),
        Some(Value::Object(map)) => Ok(map.get(key)),
        Some(_) => Ok(None),
    }
}

/// `Object.keys(value)` for a defined JSON value: an object's keys, an array's or a string's (UTF-16) indices, none
/// for numbers and booleans.
fn js_object_keys(value: &Value) -> Vec<String> {
    match value {
        Value::Object(map) => map.keys().cloned().collect(),
        Value::Array(items) => (0..items.len()).map(|i| i.to_string()).collect(),
        Value::String(text) => (0..text.encode_utf16().count())
            .map(|i| i.to_string())
            .collect(),
        _ => Vec::new(),
    }
}

fn flat_entity_not_found() -> GqlError {
    GqlError::FlatEntityMaps {
        message: "Could not find flat entity in maps".to_string(),
        code: "ENTITY_NOT_FOUND".to_string(),
    }
}

/// `GraphqlQuerySelectedFieldsParser` (with its relation and aggregate parsers).
pub struct GraphqlQuerySelectedFieldsParser<'a, H: SelectedFieldsHooks> {
    metadata: &'a TailMetadata,
    hooks: &'a H,
}

impl<'a, H: SelectedFieldsHooks> GraphqlQuerySelectedFieldsParser<'a, H> {
    pub fn new(metadata: &'a TailMetadata, hooks: &'a H) -> Self {
        Self { metadata, hooks }
    }

    /// `parse(graphqlSelectedFields, flatObjectMetadata, isFromOneToManyRelation)`. A root connection (a selection
    /// that has an `edges` key) is unwrapped to `edges.node` after the aggregates of the root are taken.
    pub fn parse(
        &self,
        selected_fields: &Value,
        object: &TailObject,
        is_from_one_to_many_relation: bool,
    ) -> Result<GraphqlQuerySelectedFieldsResult, GqlError> {
        let mut accumulator = GraphqlQuerySelectedFieldsResult::default();
        if js_object_keys(selected_fields)
            .iter()
            .any(|key| key == "edges")
        {
            self.parse_aggregates(selected_fields, object, &mut accumulator);
            let edges = js_get(Some(selected_fields), "edges")?;
            let node = js_get(edges, "node")?;
            self.parse_record_fields(node, object, &mut accumulator, is_from_one_to_many_relation)?;
            return Ok(accumulator);
        }
        self.parse_aggregates(selected_fields, object, &mut accumulator);
        self.parse_record_fields(
            Some(selected_fields),
            object,
            &mut accumulator,
            is_from_one_to_many_relation,
        )?;
        Ok(accumulator)
    }

    /// `GraphqlQuerySelectedFieldsAggregateParser.parse`: every selected name that is an available aggregation of
    /// the object's fields (ids missing from the field map are skipped).
    fn parse_aggregates(
        &self,
        selected_fields: &Value,
        object: &TailObject,
        accumulator: &mut GraphqlQuerySelectedFieldsResult,
    ) {
        let fields: Vec<&TailField> = object
            .field_ids
            .iter()
            .filter_map(|id| self.metadata.field_or_none(id))
            .collect();
        let available = self.hooks.available_aggregations(object, &fields);
        for selected in js_object_keys(selected_fields) {
            if let Some(aggregation) = available.get(&selected) {
                accumulator.aggregate.insert(selected, aggregation.clone());
            } else if is_object_prototype_function(&selected) {
                // `availableAggregations['toString']` is the inherited function: truthy, so it is stored
                accumulator.aggregate.insert(selected, function_value());
            }
        }
    }

    fn parse_record_fields(
        &self,
        selected_fields: Option<&Value>,
        object: &TailObject,
        accumulator: &mut GraphqlQuerySelectedFieldsResult,
        is_from_one_to_many_relation: bool,
    ) -> Result<(), GqlError> {
        for field_id in &object.field_ids {
            let field = self
                .metadata
                .field_or_none(field_id)
                .ok_or_else(flat_entity_not_found)?;
            if field.field_type == FieldType::Relation {
                let join_column_name = format!("{}Id", field.name);
                if is_defined(js_get(selected_fields, &join_column_name)?) {
                    accumulator
                        .select
                        .insert(join_column_name, Value::Bool(true));
                }
                let value = js_get(selected_fields, &field.name)?;
                let Some(value) = value.filter(|v| !v.is_null()) else {
                    continue;
                };
                self.parse_relation_field(field, value, accumulator, is_from_one_to_many_relation)?;
                continue;
            }
            if field.field_type == FieldType::MorphRelation && !field.is_morph_relation_head() {
                let target = field
                    .relation_target_object_metadata_id
                    .as_deref()
                    .and_then(|id| self.metadata.object_or_none(id));
                // `!fieldMetadata.settings?.relationType`: missing, null or empty
                if field.relation_type.as_deref().is_none_or(str::is_empty) || target.is_none() {
                    continue;
                }
                let join_column_name = format!("{}Id", field.name);
                if is_defined(js_get(selected_fields, &join_column_name)?) {
                    accumulator
                        .select
                        .insert(join_column_name, Value::Bool(true));
                }
                let value = js_get(selected_fields, &field.name)?;
                let Some(value) = value.filter(|v| !v.is_null()) else {
                    continue;
                };
                self.parse_relation_field(field, value, accumulator, is_from_one_to_many_relation)?;
                continue;
            }
            if is_composite_field_metadata_type(field_type_text(field)) {
                let value = js_get(selected_fields, &field.name)?;
                let Some(value) = value.filter(|v| !v.is_null()) else {
                    continue;
                };
                let composite = parse_composite_field(field, value)?;
                accumulator.select.extend(composite);
                continue;
            }
            if is_defined(js_get(selected_fields, &field.name)?) {
                accumulator
                    .select
                    .insert(field.name.clone(), Value::Bool(true));
            }
        }
        Ok(())
    }

    /// `GraphqlQuerySelectedFieldsRelationParser.parseRelationField`.
    fn parse_relation_field(
        &self,
        field: &TailField,
        field_value: &Value,
        accumulator: &mut GraphqlQuerySelectedFieldsResult,
        is_from_one_to_many_relation: bool,
    ) -> Result<(), GqlError> {
        // `!fieldValue || typeof fieldValue !== 'object'`: only objects and arrays go on
        if !matches!(field_value, Value::Object(_) | Value::Array(_)) {
            return Ok(());
        }
        let field_key = field.name.as_str();
        let is_one_to_many_relation = field.relation_type.as_deref() == Some("ONE_TO_MANY");
        if is_from_one_to_many_relation && is_one_to_many_relation {
            accumulator.has_at_least_two_nested_one_to_many_relations = true;
        }
        accumulator
            .relations
            .insert(field_key.to_string(), Value::Bool(true));
        let Some(target_id) = field.relation_target_object_metadata_id.as_deref() else {
            return Err(GqlError::Plain(format!(
                "Relation target object metadata id not found for field {}",
                field.name
            )));
        };
        let target = self
            .metadata
            .object_or_none(target_id)
            .ok_or_else(flat_entity_not_found)?;
        let relation = self.parse(
            field_value,
            target,
            is_from_one_to_many_relation || is_one_to_many_relation,
        )?;

        let mut select = Map::new();
        select.insert("id".into(), Value::Bool(true));
        select.extend(relation.select);
        accumulator
            .select
            .insert(field_key.to_string(), Value::Object(select));
        accumulator
            .relations
            .insert(field_key.to_string(), Value::Object(relation.relations));
        accumulator
            .aggregate
            .insert(field_key.to_string(), Value::Object(relation.aggregate));
        accumulator.relation_fields_count += relation.relation_fields_count + 1;
        accumulator.has_at_least_two_nested_one_to_many_relations |=
            relation.has_at_least_two_nested_one_to_many_relations;

        let mut nested = Map::new();
        if is_one_to_many_relation && is_plain_object(Some(field_value)) {
            if let Some(Value::Object(arguments)) = field_value.get("__arguments") {
                nested = self.resolve_query_args(arguments, target)?;
            }
        }
        nested.insert(
            "nestedRelationQueryArgsByFieldName".into(),
            Value::Object(relation.nested_relation_query_args_by_field_name),
        );
        accumulator
            .nested_relation_query_args_by_field_name
            .insert(field_key.to_string(), Value::Object(nested));
        Ok(())
    }

    /// `resolveQueryArgs`: the processed filter; `orderBy` plus the id tie-breaker when `orderBy` or `first` is given;
    /// `first`.
    fn resolve_query_args(
        &self,
        arguments: &Map<String, Value>,
        target: &TailObject,
    ) -> Result<Map<String, Value>, GqlError> {
        let extracted = self.hooks.extract_nested_relation_query_args(arguments)?;
        let filter = self
            .hooks
            .process_filter(extracted.filter.as_ref(), target, self.metadata)?;
        let defined = |v: &Option<Value>| v.as_ref().is_some_and(|x| !x.is_null());
        let order_by = if defined(&extracted.order_by) || defined(&extracted.first) {
            let mut items = match &extracted.order_by {
                Some(Value::Array(items)) => items.clone(),
                None | Some(Value::Null) => Vec::new(),
                Some(_) => return Err(GqlError::Type("orderBy is not iterable".to_string())),
            };
            items.push(default_id_order_by_tiebreaker());
            Some(Value::Array(items))
        } else {
            None
        };
        let mut out = Map::new();
        for (key, value) in [
            ("filter", filter),
            ("orderBy", order_by),
            ("first", extracted.first),
        ] {
            if let Some(value) = value {
                out.insert(key.to_string(), value);
            }
        }
        Ok(out)
    }
}

/// `parseCompositeField`: every sub-field key but `__typename` must be a property of the composite type; each gives
/// `<field><Capitalized sub-field>: true`.
fn parse_composite_field(
    field: &TailField,
    field_value: &Value,
) -> Result<Map<String, Value>, GqlError> {
    let type_text = field_type_text(field);
    let Some(definition) = composite_type_definition(&field.field_type) else {
        return Err(GqlError::Plain(format!(
            "Composite type definition not found for type: {type_text}"
        )));
    };
    let mut out = Map::new();
    for key in js_object_keys(field_value) {
        if key == "__typename" {
            continue;
        }
        if !definition
            .properties
            .iter()
            .any(|property| property.name == key)
        {
            return Err(GqlError::Plain(format!(
                "Sub field metadata not found for composite type: {type_text}"
            )));
        }
        out.insert(
            format!("{}{}", field.name, capitalize(&key)),
            Value::Bool(true),
        );
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graphql_ast_helpers::js_number_value;
    use crate::graphql_ast_helpers::test_support::{expected, replay, same};
    use crate::port_errors::{
        CommonQueryRunnerException, CommonQueryRunnerExceptionCode, PortError,
    };
    use crate::tail_support::golden;
    use serde_json::json;
    use std::cell::RefCell;
    use std::collections::HashMap;

    fn spec_metadata() -> TailMetadata {
        let field = |id: &str, name: &str, ty: &str| json!({"workspaceId": "workspace-id", "universalIdentifier": id, "label": name, "id": id, "name": name, "type": ty});
        let mut fund = field("fund-field", "fund", "RELATION");
        fund["settings"] = json!({"relationType": "ONE_TO_MANY"});
        fund["relationTargetObjectMetadataId"] = json!("company-object-id");
        let fields = vec![
            field("lead-id-field", "id", "UUID"),
            fund,
            field("company-id-field", "id", "UUID"),
            field("company-name-field", "name", "TEXT"),
        ];
        let objects = vec![
            json!({"workspaceId": "workspace-id", "universalIdentifier": "investor-lead-object-id", "id": "investor-lead-object-id", "nameSingular": "investorLead", "fieldIds": ["lead-id-field", "fund-field"]}),
            json!({"workspaceId": "workspace-id", "universalIdentifier": "company-object-id", "id": "company-object-id", "nameSingular": "company", "fieldIds": ["company-id-field", "company-name-field"]}),
        ];
        TailMetadata::from_flat(&objects, &fields)
    }

    // ---- graphql-selected-fields-relation.parser.spec.ts (2 cases) ----
    #[test]
    fn should_ignore_a_relation_selected_as_a_boolean() {
        let metadata = spec_metadata();
        let parser = GraphqlQuerySelectedFieldsParser::new(&metadata, &RealHooks);
        let lead = metadata.object_or_none("investor-lead-object-id").unwrap();
        let result = parser
            .parse(&json!({"id": true, "fund": true}), lead, false)
            .unwrap();
        assert_eq!(Value::Object(result.select), json!({"id": true}));
        assert_eq!(Value::Object(result.relations), json!({}));
        assert_eq!(result.relation_fields_count, 0);
    }

    #[test]
    fn should_hydrate_a_relation_selected_as_a_nested_object() {
        let metadata = spec_metadata();
        let parser = GraphqlQuerySelectedFieldsParser::new(&metadata, &RealHooks);
        let lead = metadata.object_or_none("investor-lead-object-id").unwrap();
        let result = parser
            .parse(
                &json!({"id": true, "fund": {"id": true, "name": true}}),
                lead,
                false,
            )
            .unwrap();
        assert_eq!(result.select["fund"], json!({"id": true, "name": true}));
        assert_eq!(result.relations["fund"], json!({}));
        assert_eq!(result.relation_fields_count, 1);
    }

    // ---- own (no upstream tests for the main and aggregate parsers) ----
    #[test]
    fn reading_through_a_null_node_is_a_type_error() {
        let metadata = spec_metadata();
        let parser = GraphqlQuerySelectedFieldsParser::new(&metadata, &RealHooks);
        let lead = metadata.object_or_none("investor-lead-object-id").unwrap();
        assert_eq!(
            parser
                .parse(&json!({"edges": null}), lead, false)
                .unwrap_err(),
            GqlError::Type("Cannot read properties of null (reading 'node')".into())
        );
        assert_eq!(
            parser
                .parse(&json!({"edges": {}}), lead, false)
                .unwrap_err(),
            GqlError::Type("Cannot read properties of undefined (reading 'id')".into())
        );
    }

    // ---- golden ----
    /// Replays the collaborators the generator recorded for one row.
    struct Recorded {
        aggregations: Map<String, Value>,
        extract: Vec<Value>,
        filter_calls: RefCell<Vec<Value>>,
    }

    fn recorded_error(throws: &Value) -> GqlError {
        let message = throws["message"].as_str().unwrap().to_string();
        match (
            throws["class"].as_str(),
            throws["code"]
                .as_str()
                .and_then(CommonQueryRunnerExceptionCode::from_code),
        ) {
            (Some("CommonQueryRunnerException"), Some(code)) => GqlError::Port(
                PortError::CommonQueryRunner(CommonQueryRunnerException::new(
                    message,
                    code,
                    throws["userFriendlyMessage"].as_str().unwrap_or(""),
                )),
            ),
            _ => GqlError::Plain(message),
        }
    }

    fn optional_value(value: &Value) -> Option<Value> {
        if golden::is_undefined(value) {
            None
        } else {
            Some(expected(value).expect("representable"))
        }
    }

    impl SelectedFieldsHooks for Recorded {
        fn available_aggregations(
            &self,
            object: &TailObject,
            _: &[&TailField],
        ) -> Map<String, Value> {
            self.aggregations[&object.id].as_object().unwrap().clone()
        }

        fn extract_nested_relation_query_args(
            &self,
            arguments: &Map<String, Value>,
        ) -> Result<ExtractedNestedRelationQueryArgs, GqlError> {
            let args = Value::Object(arguments.clone());
            let call = self
                .extract
                .iter()
                .find(|c| expected(&c["args"]).is_some_and(|a| same(&a, &args)))
                .unwrap_or_else(|| panic!("no recorded extract call for {args}"));
            if let Some(throws) = call.get("throws") {
                return Err(recorded_error(throws));
            }
            let out = &call["output"];
            Ok(ExtractedNestedRelationQueryArgs {
                filter: optional_value(&out["filter"]),
                order_by: optional_value(&out["orderBy"]),
                first: optional_value(&out["first"]),
            })
        }

        fn process_filter(
            &self,
            filter: Option<&Value>,
            object: &TailObject,
            _: &TailMetadata,
        ) -> Result<Option<Value>, GqlError> {
            let mut calls = self.filter_calls.borrow_mut();
            assert!(!calls.is_empty(), "an unrecorded filter call");
            let call = calls.remove(0);
            assert_eq!(
                call["objectId"].as_str(),
                Some(object.id.as_str()),
                "filter call order"
            );
            assert_eq!(
                optional_value(&call["filter"]).as_ref(),
                filter,
                "filter call order"
            );
            if let Some(throws) = call.get("throws") {
                return Err(recorded_error(throws));
            }
            Ok(optional_value(&call["output"]))
        }
    }

    fn canonical(value: &Value) -> Value {
        match value {
            Value::Number(n) => js_number_value(n.as_f64().unwrap()),
            Value::Array(items) => Value::Array(items.iter().map(canonical).collect()),
            Value::Object(map) => {
                Value::Object(map.iter().map(|(k, v)| (k.clone(), canonical(v))).collect())
            }
            other => other.clone(),
        }
    }

    #[test]
    fn golden_tail_selected_fields_parser() {
        let text = include_str!("../../../contract/js-golden/tail-selected-fields-parser.json");
        let doc: Value = serde_json::from_str(text).unwrap();
        let mut fixtures: HashMap<String, (TailMetadata, Map<String, Value>)> = HashMap::new();
        for (name, fx) in doc["fixtures"].as_object().unwrap() {
            let metadata = TailMetadata::from_flat(
                fx["flatObjectMetadatas"].as_array().unwrap(),
                fx["flatFieldMetadatas"].as_array().unwrap(),
            );
            fixtures.insert(
                name.clone(),
                (
                    metadata,
                    fx["availableAggregations"].as_object().unwrap().clone(),
                ),
            );
        }
        let rows = golden::rows(text);
        let mut replayed = 0;
        replay(&rows, |i, row| {
            let (metadata, aggregations) = &fixtures[row["fixture"].as_str().unwrap()];
            let input = &row["input"];
            let hooks = Recorded {
                aggregations: aggregations.clone(),
                extract: row["hooks"]["extractNestedRelationQueryArgs"]
                    .as_array()
                    .unwrap()
                    .clone(),
                filter_calls: RefCell::new(
                    row["hooks"]["filterArgProcessor"]
                        .as_array()
                        .unwrap()
                        .clone(),
                ),
            };
            let parser = GraphqlQuerySelectedFieldsParser::new(metadata, &hooks);
            let object = metadata
                .object_or_none(input["objectId"].as_str().unwrap())
                .unwrap();
            let from = golden::get(input, "isFromOneToManyRelation")
                .is_some_and(|v| v == &Value::Bool(true));
            let selected = expected(&input["selectedFields"]).unwrap();
            let actual = parser.parse(&selected, object, from);
            assert!(
                hooks.filter_calls.borrow().is_empty(),
                "row {i}: recorded filter calls left over"
            );
            if let Some(throws) = row.get("throws") {
                let error = actual.expect_err("must throw");
                assert_eq!(
                    error.message(),
                    throws["message"].as_str().unwrap(),
                    "row {i}"
                );
                if let Some(code) = throws["code"].as_str() {
                    assert_eq!(error.code(), Some(code), "row {i}");
                }
            } else {
                let actual = actual
                    .unwrap_or_else(|e| panic!("row {i} threw {e}"))
                    .to_json();
                let want = expected(&row["output"]).unwrap();
                assert!(same(&actual, &want), "row {i}: got {actual} want {want}");
                assert_eq!(
                    serde_json::to_string(&canonical(&actual)).unwrap(),
                    serde_json::to_string(&canonical(&want)).unwrap(),
                    "row {i} key order"
                );
            }
            replayed += 1;
        });
        assert_eq!((rows.len(), replayed), (547, 547));
    }

    /// `expected` (graphql_ast_helpers::test_support) that also keeps the `function` tag: an `Object.prototype` member
    /// selected by name is stored by upstream as the inherited function.
    fn expected_with_functions(value: &Value) -> Option<Value> {
        if golden::tag(value) == Some("function") {
            return Some(value.clone());
        }
        match value {
            Value::Array(items) => items
                .iter()
                .map(expected_with_functions)
                .collect::<Option<Vec<_>>>()
                .map(Value::Array),
            Value::Object(map) if golden::tag(value).is_none() => {
                let mut out = Map::new();
                for (key, item) in map {
                    if golden::is_undefined(item) {
                        continue;
                    }
                    out.insert(key.clone(), expected_with_functions(item)?);
                }
                Some(Value::Object(out))
            }
            other => expected(other),
        }
    }

    /// Replays every row of a parser golden file through [`RealHooks`] (no recorded collaborator): the three real ports
    /// answer. Returns the number of rows replayed and how many of them hold a stored function.
    /// The rows come from v2.59.3 (the parser is another one in v2.74.0), the filter processor below it from v2.74.0.
    fn message_of_v2_74_0(message: &str) -> String {
        if message.ends_with(" must have exactly one operator") {
            format!(
                "{message}. {}",
                crate::filter_arg_processor::FILTER_RANGE_HINT
            )
        } else if message.starts_with("Field metadata not found for field ") {
            crate::filter_arg_processor::PROTOTYPE_ID_MESSAGE.to_string()
        } else {
            message.to_string()
        }
    }

    fn replay_with_real_hooks(text: &str) -> (usize, usize) {
        let doc: Value = serde_json::from_str(text).unwrap();
        let mut fixtures: HashMap<String, TailMetadata> = HashMap::new();
        for (name, fx) in doc["fixtures"].as_object().unwrap() {
            fixtures.insert(
                name.clone(),
                TailMetadata::from_flat(
                    fx["flatObjectMetadatas"].as_array().unwrap(),
                    fx["flatFieldMetadatas"].as_array().unwrap(),
                ),
            );
        }
        let rows = golden::rows(text);
        let mut with_functions = 0;
        let replayed = replay(&rows, |i, row| {
            let metadata = &fixtures[row["fixture"].as_str().unwrap()];
            let input = &row["input"];
            let parser = GraphqlQuerySelectedFieldsParser::new(metadata, &RealHooks);
            let object = metadata
                .object_or_none(input["objectId"].as_str().unwrap())
                .unwrap();
            let from = golden::get(input, "isFromOneToManyRelation")
                .is_some_and(|v| v == &Value::Bool(true));
            let selected = expected(&input["selectedFields"]).unwrap();
            let actual = parser.parse(&selected, object, from);
            if let Some(throws) = row.get("throws") {
                let error = actual.expect_err("must throw");
                assert_eq!(
                    error.message(),
                    message_of_v2_74_0(throws["message"].as_str().unwrap()),
                    "row {i}"
                );
                if let (Some(code), false) = (
                    throws["code"].as_str(),
                    error.message() == crate::filter_arg_processor::PROTOTYPE_ID_MESSAGE,
                ) {
                    assert_eq!(error.code(), Some(code), "row {i}");
                }
            } else {
                let actual = actual
                    .unwrap_or_else(|e| panic!("row {i} threw {e}"))
                    .to_json();
                let want = expected_with_functions(&row["output"]).unwrap();
                assert!(same(&actual, &want), "row {i}: got {actual} want {want}");
                assert_eq!(
                    serde_json::to_string(&canonical(&actual)).unwrap(),
                    serde_json::to_string(&canonical(&want)).unwrap(),
                    "row {i} key order"
                );
            }
        });
        for row in &rows {
            if row.to_string().contains("\"$js\":\"function\"") {
                with_functions += 1;
            }
        }
        (replayed, with_functions)
    }

    /// The 547 rows of `tail-selected-fields-parser.json` again, with the three real ports in place of the recorded
    /// collaborators: Q-029 builds the aggregations, Q-027 extracts the nested arguments, Q-035 validates the filters.
    #[test]
    fn golden_tail_selected_fields_parser_with_the_real_ports() {
        let (replayed, with_functions) = replay_with_real_hooks(include_str!(
            "../../../contract/js-golden/tail-selected-fields-parser.json"
        ));
        assert_eq!((replayed, with_functions), (547, 0));
    }

    /// `selected-fields-parser-real.json`: rows made with the real classes only (no recording), over the same
    /// fixtures, with filters of every operator / field type behind nested to-many relations, aggregates of every
    /// type and the `Object.prototype` names selected as fields.
    #[test]
    fn golden_selected_fields_parser_real() {
        let (replayed, with_functions) = replay_with_real_hooks(include_str!(
            "../../../contract/js-golden/selected-fields-parser-real.json"
        ));
        assert_eq!(replayed, 1544);
        assert!(
            with_functions >= 30,
            "{with_functions} rows store a function"
        );
    }

    /// The upstream helpers this module calls, replayed through the functions it calls them with:
    /// `capitalize` (shared-string-helpers.json) and `isPlainObject` (shared-isEmptyObject-isPlainObject.json; rows
    /// that are not expressible / optional, or a top-level `undefined`, which this module never passes, are skipped
    /// and counted).
    #[test]
    fn golden_shared_helpers_used_by_the_parser() {
        let mut capitalized = 0;
        for row in golden::rows(include_str!(
            "../../../contract/js-golden/shared-string-helpers.json"
        )) {
            if row["function"] == "capitalize" {
                assert_eq!(
                    capitalize(row["input"].as_str().unwrap()),
                    row["output"].as_str().unwrap(),
                    "{row}"
                );
                capitalized += 1;
            }
        }
        let mut plain = 0;
        let mut skipped = 0;
        for row in golden::rows(include_str!(
            "../../../contract/js-golden/shared-isEmptyObject-isPlainObject.json"
        )) {
            if row["function"] != "isPlainObject" {
                continue;
            }
            if row["expressible"] == Value::Bool(false)
                || row.get("optional").is_some()
                || golden::is_undefined(&row["input"])
            {
                skipped += 1;
                continue;
            }
            assert_eq!(
                Value::Bool(is_plain_object(Some(&row["input"]))),
                row["output"],
                "{row}"
            );
            plain += 1;
        }
        assert_eq!((capitalized, plain, skipped), (183, 22, 5));
    }
}
