//! Q-055 `view_filter_to_gql_filter`: a saved view's filters and filter groups -> the GraphQL filter object the
//! record API takes.
//!
//! Ports (under `packages/twenty-shared/src/utils/filter/`):
//!
//! - `turnRecordFilterIntoGqlOperationFilter.ts` (`turnRecordFilterIntoRecordGqlOperationFilter`,
//!   `getTraversalFieldName`, `buildDirectFieldGqlOperationFilter`, `getRelationFilterJoinColumnNames`,
//!   `combineRelationJoinColumnFilters`, `parseNumericFilterValue`, `parseActorSourceFilterValue`) ->
//!   [`turn_record_filter_into_record_gql_operation_filter`]
//! - `compute-record-gql-operation-filter/for-composite-field/computeGqlOperationFilterForEmails.ts` /
//!   `...ForLinks.ts` -> [`compute_gql_operation_filter_for_emails`], [`compute_gql_operation_filter_for_links`]
//! - `turnRecordFilterGroupIntoGqlOperationFilter.ts` -> [`turn_record_filter_groups_into_gql_operation_filter`]
//! - `computeRecordGqlOperationFilter.ts` -> [`compute_record_gql_operation_filter`]
//!
//! The arms follow upstream's `switch` in its order. `Temporal.Now` is a parameter: [`NowContext`] carries the clock
//! reading and the process (system) time zone, which upstream uses where the filter value dependencies give no
//! `timeZone` (`Temporal.Now.plainDateISO(undefined)`) and where a relative value names no zone.
//!
//! Output: `Ok(None)` is upstream's `undefined` (the filter is dropped); numbers that JSON cannot hold (`NaN` from
//! `parseFloat('abc')`, `Infinity`, `-0`) are tagged values, see [`js_number_value`]. Errors keep upstream's class,
//! message and code ([`ViewFilterError`]).

use crate::relative_date_filters::{
    get_next_period_start, get_period_start, resolve_date_filter, resolve_date_time_filter,
    resolve_relative_date_filter_stringified, DateTimePeriod, NowContext, ResolvedDateFilterValue,
    ResolvedDateTimeFilterValue,
};
use crate::tail_instant::{now_plain_date_iso, Instant, PlainDate};
use crate::tail_support::{Nullish, ViewFilterOperand};
use crate::tail_zoned::{Duration, ZonedDateTime};
use crate::view_filter_empty::{
    check_if_should_compute_emptiness_filter, compute_morph_relation_gql_field_name,
    compute_morph_relation_join_column_names, generate_ilike_filters_for_composite_fields,
    get_empty_record_gql_operation_filter, get_filter_type_from_field_type, ilike, is_null,
    is_record_filter_value_valid, like, non_empty_morph_relations, nullish_template, obj, sub,
    FieldShared, RecordFilter, RecordFilterGroup, RecordFilterValueDependencies,
};
use crate::view_filter_schemas::{
    actor_source_filter_value, array_of_strings_or_variables, array_of_uuid_or_variable,
    boolean_filter_value, convert_currency_amount_to_currency_micros,
    convert_greater_than_or_equal_rating_to_array_of_rating_values,
    convert_less_than_or_equal_rating_to_array_of_rating_values, convert_rating_to_rating_value,
    instant_filter_value, js_number_value, js_parse_float, js_trim, json_parse,
    json_relation_filter_value, numeric_filter_value, plain_date_or_instant_filter_value,
    PlainDateOrInstant, RelationFilterValue, ViewFilterError, FIELD_ACTOR_SOURCES,
};
use serde_json::{json, Value};
use std::collections::HashMap;

/// `Map<string, FieldShared>` built from a list (`new Map(fields.map(f => [f.id, f]))`: the last field of an id
/// wins).
#[derive(Debug, Clone, Default)]
pub struct FieldMap {
    by_id: HashMap<String, FieldShared>,
}

impl FieldMap {
    pub fn new(fields: &[FieldShared]) -> FieldMap {
        let mut by_id = HashMap::new();
        for f in fields {
            by_id.insert(f.id.clone(), f.clone());
        }
        FieldMap { by_id }
    }

    pub fn get(&self, id: &str) -> Option<&FieldShared> {
        self.by_id.get(id)
    }
}

type FilterResult = Result<Option<Value>, ViewFilterError>;

fn unknown_operand(operand: ViewFilterOperand, filter_type: &str) -> ViewFilterError {
    ViewFilterError::Error(format!(
        "Unknown operand {} for {} filter",
        operand.as_str(),
        filter_type
    ))
}

/// `parseNumericFilterValue(value)`: the schema's number, else `parseFloat(value)` (both are `parseFloat` of the
/// value; the schema only decides which branch returns it).
fn parse_numeric_filter_value(value: &str) -> f64 {
    numeric_filter_value(Some(Some(value))).unwrap_or_else(|_| js_parse_float(value))
}

/// `parseActorSourceFilterValue(value)`: the schema's list, else `JSON.parse(value)` as it is (any JSON value).
fn parse_actor_source_filter_value(value: &str) -> Result<Value, ViewFilterError> {
    match actor_source_filter_value(Some(Some(value))) {
        Ok(list) => Ok(json!(list)),
        Err(_) => json_parse(value).map_err(ViewFilterError::Syntax),
    }
}

/// `jsonRelationFilterValueSchema.catch({...false, selectedRecordIds: arrayOfUuidOrVariableSchema.parse(value)})
/// .parse(value)`.
fn relation_value_or_catch(record_filter: &RecordFilter) -> RelationFilterValue {
    json_relation_filter_value(record_filter.schema_input()).unwrap_or_else(|_| {
        RelationFilterValue {
            is_current_workspace_member_selected: Some(false),
            is_current_record_selected: Some(false),
            selected_record_ids: array_of_uuid_or_variable(record_filter.schema_input()),
        }
    })
}

/// `getTraversalFieldName({sourceFieldMetadataItem, targetFieldMetadataItem})`.
fn get_traversal_field_name(
    source: &FieldShared,
    target: &FieldShared,
) -> Result<String, ViewFilterError> {
    if source.field_type != "MORPH_RELATION" {
        return Ok(source.name.clone());
    }
    let traversed = target.relation_source_object_metadata_id.as_deref();
    let matching = source.morph_relations.as_deref().and_then(|relations| {
        relations
            .iter()
            .find(|m| Some(m.target_object_metadata_id.as_str()) == traversed)
    });
    match matching {
        Some(m) => compute_morph_relation_gql_field_name(&source.name, m),
        None => Err(ViewFilterError::custom(
            format!(
                "No morph relation on field {} targets the traversed object {}",
                source.name,
                traversed.unwrap_or("undefined")
            ),
            "UNRESOLVED_MORPH_RELATION_TRAVERSAL",
        )),
    }
}

/// `turnRecordFilterIntoRecordGqlOperationFilter({recordFilter, fieldMetadataItemById, filterValueDependencies})`.
pub fn turn_record_filter_into_record_gql_operation_filter(
    record_filter: &RecordFilter,
    field_metadata_item_by_id: &FieldMap,
    filter_value_dependencies: &RecordFilterValueDependencies,
    now: &NowContext<'_>,
) -> FilterResult {
    let source = match field_metadata_item_by_id.get(&record_filter.field_metadata_id) {
        Some(f) => f,
        None => return Ok(None),
    };
    if !is_record_filter_value_valid(record_filter.operand, &record_filter.value) {
        return Ok(None);
    }
    if source.field_type == "RELATION" || source.field_type == "MORPH_RELATION" {
        if let Nullish::Value(target_id) = &record_filter.relation_target_field_metadata_id {
            let target = match field_metadata_item_by_id.get(target_id) {
                Some(t) => t,
                None => return Ok(None),
            };
            let traversal = get_traversal_field_name(source, target)?;
            let inner_filter = RecordFilter {
                field_metadata_id: target.id.clone(),
                relation_target_field_metadata_id: Nullish::Null,
                ..record_filter.clone()
            };
            let inner = build_direct_field_gql_operation_filter(
                &inner_filter,
                target,
                filter_value_dependencies,
                now,
            )?;
            return Ok(inner.map(|i| obj(&traversal, i)));
        }
    }
    build_direct_field_gql_operation_filter(record_filter, source, filter_value_dependencies, now)
}

/// `getRelationFilterJoinColumnNames({fieldMetadataItem})`.
fn get_relation_filter_join_column_names(
    field: &FieldShared,
) -> Result<Vec<String>, ViewFilterError> {
    match non_empty_morph_relations(field) {
        Some(relations) if field.field_type == "MORPH_RELATION" => {
            compute_morph_relation_join_column_names(&field.name, Some(relations))
        }
        _ => Ok(vec![format!("{}Id", field.name)]),
    }
}

/// `combineRelationJoinColumnFilters({joinColumnFilters, logicalOperator})`.
fn combine_relation_join_column_filters(mut filters: Vec<Value>, logical_operator: &str) -> Value {
    if filters.len() == 1 {
        filters.remove(0)
    } else {
        obj(logical_operator, Value::Array(filters))
    }
}

fn instant_text(zoned: &ZonedDateTime) -> String {
    Instant::of_zoned(zoned).to_string_iso()
}

fn range(name: &str, gte: String, lt: String) -> Value {
    json!({ "and": [obj(name, json!({ "gte": gte })), obj(name, json!({ "lt": lt }))] })
}

/// `buildDirectFieldGqlOperationFilter({recordFilter, fieldMetadataItem, filterValueDependencies})`.
fn build_direct_field_gql_operation_filter(
    record_filter: &RecordFilter,
    field: &FieldShared,
    deps: &RecordFilterValueDependencies,
    now: &NowContext<'_>,
) -> FilterResult {
    let operand = record_filter.operand;
    if check_if_should_compute_emptiness_filter(operand, &field.field_type) {
        return get_empty_record_gql_operation_filter(operand, field, record_filter).map(Some);
    }
    let sub_field_name = record_filter.sub_field();
    let is_sub_field_filter = sub_field_name.is_some();
    let filter_type = get_filter_type_from_field_type(&field.field_type);
    let name = field.name.as_str();
    let value = record_filter.value_text();
    use ViewFilterOperand as Op;
    match filter_type {
        "TEXT" => match operand {
            Op::Contains => Ok(Some(obj(name, ilike(&value)))),
            Op::DoesNotContain => Ok(Some(json!({ "not": obj(name, ilike(&value)) }))),
            Op::Is => Ok(Some(obj(name, raw("eq", &record_filter.value)))),
            Op::IsNot => Ok(Some(json!({ "or": [
                obj(name, raw("neq", &record_filter.value)),
                obj(name, is_null()),
            ]}))),
            _ => Err(ViewFilterError::custom(
                format!(
                    "Unknown operand {} for {} filter",
                    operand.as_str(),
                    filter_type
                ),
                "UNKNOWN_OPERAND_FOR_FILTER",
            )),
        },
        "TS_VECTOR" => match operand {
            Op::VectorSearch => Ok(Some(obj(name, raw("search", &record_filter.value)))),
            _ => Err(unknown_operand(operand, filter_type)),
        },
        "RAW_JSON" | "FILES" => match operand {
            Op::Contains => Ok(Some(obj(name, ilike(&value)))),
            Op::DoesNotContain => Ok(Some(json!({ "or": [
                { "not": obj(name, ilike(&value)) },
                obj(name, is_null()),
            ]}))),
            _ => Err(unknown_operand(operand, filter_type)),
        },
        "DATE" => date_filter(record_filter, name, deps, now),
        "DATE_TIME" => date_time_filter(record_filter, name, deps, now),
        "RATING" => {
            let number = || parse_numeric_filter_value(&value);
            match operand {
                Op::Is => Ok(Some(obj(
                    name,
                    json!({ "eq": convert_rating_to_rating_value(number()) }),
                ))),
                Op::IsNot => Ok(Some(json!({ "not": obj(
                    name,
                    json!({ "eq": convert_rating_to_rating_value(number()) }),
                ) }))),
                Op::GreaterThanOrEqual => Ok(Some(obj(
                    name,
                    json!({ "in": convert_greater_than_or_equal_rating_to_array_of_rating_values(number()) }),
                ))),
                Op::LessThanOrEqual => Ok(Some(obj(
                    name,
                    json!({ "in": convert_less_than_or_equal_rating_to_array_of_rating_values(number()) }),
                ))),
                _ => Err(unknown_operand(operand, filter_type)),
            }
        }
        "NUMBER" => {
            let key = match operand {
                Op::GreaterThanOrEqual => "gte",
                Op::LessThanOrEqual => "lte",
                Op::Is => "eq",
                Op::IsNot => "neq",
                _ => return Err(unknown_operand(operand, filter_type)),
            };
            Ok(Some(obj(
                name,
                obj(key, js_number_value(parse_numeric_filter_value(&value))),
            )))
        }
        "RELATION" => {
            let parsed = relation_value_or_catch(record_filter);
            let mut record_ids: Vec<String> = parsed.selected_record_ids.clone();
            if parsed.is_current_workspace_member_selected == Some(true) {
                record_ids.extend(deps.current_workspace_member_id.clone());
            }
            if parsed.is_current_record_selected == Some(true) {
                record_ids.extend(deps.current_record_id.clone());
            }
            if record_ids.is_empty() {
                return Ok(None);
            }
            let columns = get_relation_filter_join_column_names(field)?;
            if columns.is_empty() {
                return Ok(None);
            }
            match operand {
                Op::Is => Ok(Some(combine_relation_join_column_filters(
                    columns
                        .iter()
                        .map(|c| obj(c, json!({ "in": record_ids })))
                        .collect(),
                    "or",
                ))),
                Op::IsNot => Ok(Some(combine_relation_join_column_filters(
                    columns
                        .iter()
                        .map(|c| {
                            json!({ "or": [
                                { "not": obj(c, json!({ "in": record_ids })) },
                                obj(c, is_null()),
                            ]})
                        })
                        .collect(),
                    "and",
                ))),
                _ => Err(unknown_operand(operand, filter_type)),
            }
        }
        "CURRENCY" => {
            // isExpectedSubFieldName(CURRENCY, name, subFieldName) is `subFieldName === name` for the two names
            let raw_sub = match &record_filter.sub_field_name {
                Nullish::Value(s) => Some(s.as_str()),
                _ => None,
            };
            let sub_text = nullish_template(&record_filter.sub_field_name);
            if raw_sub == Some("currencyCode") {
                let codes = array_of_strings_or_variables(record_filter.schema_input())
                    .map_err(ViewFilterError::Zod)?;
                if codes.is_empty() {
                    return Ok(None);
                }
                let filter = sub(name, "currencyCode", json!({ "in": codes }));
                match operand {
                    Op::Is => Ok(Some(filter)),
                    Op::IsNot => Ok(Some(json!({ "not": filter }))),
                    _ => Err(ViewFilterError::Error(format!(
                        "Unknown operand {} for {} / {} filter",
                        operand.as_str(),
                        filter_type,
                        sub_text
                    ))),
                }
            } else if raw_sub == Some("amountMicros") || !is_sub_field_filter {
                let key = match operand {
                    Op::GreaterThanOrEqual => "gte",
                    Op::LessThanOrEqual => "lte",
                    Op::Is => "eq",
                    Op::IsNot => "neq",
                    _ => {
                        return Err(ViewFilterError::Error(format!(
                            "Unknown operand {} for {} / {}  filter",
                            operand.as_str(),
                            filter_type,
                            sub_text
                        )))
                    }
                };
                let micros =
                    convert_currency_amount_to_currency_micros(parse_numeric_filter_value(&value));
                Ok(Some(sub(
                    name,
                    "amountMicros",
                    obj(key, js_number_value(micros)),
                )))
            } else {
                Err(ViewFilterError::Error(format!(
                    "Unknown subfield {} for {} filter",
                    sub_text, filter_type
                )))
            }
        }
        "LINKS" => compute_gql_operation_filter_for_links(record_filter, field).map(Some),
        "FULL_NAME" => {
            let text = record_filter.value_for_method("trim")?;
            let full_name_filters = generate_ilike_filters_for_composite_fields(
                text,
                name,
                &["firstName", "lastName"],
                false,
            );
            match (operand, sub_field_name) {
                (Op::Contains, None) => Ok(Some(json!({ "or": full_name_filters }))),
                (Op::Contains, Some(s)) => Ok(Some(sub(name, s, ilike(&value)))),
                (Op::DoesNotContain, None) => Ok(Some(json!({ "and": full_name_filters
                    .into_iter()
                    .map(|f| json!({ "not": f }))
                    .collect::<Vec<_>>() }))),
                (Op::DoesNotContain, Some(s)) => {
                    Ok(Some(json!({ "not": sub(name, s, ilike(&value)) })))
                }
                _ => Err(unknown_operand(operand, filter_type)),
            }
        }
        "ADDRESS" => address_filter(record_filter, name, sub_field_name, &value),
        "MULTI_SELECT" | "SELECT" => {
            let options = array_of_strings_or_variables(record_filter.schema_input())
                .map_err(ViewFilterError::Zod)?;
            if options.is_empty() {
                return Ok(None);
            }
            let has_empty = options.iter().any(|o| o.is_empty());
            let non_empty: Vec<&String> = options.iter().filter(|o| !o.is_empty()).collect();
            let pick = |mut conditions: Vec<Value>, op: &str| {
                if conditions.len() == 1 {
                    conditions.remove(0)
                } else {
                    obj(op, Value::Array(conditions))
                }
            };
            match (filter_type, operand) {
                ("MULTI_SELECT", Op::Contains) => {
                    let mut conditions = Vec::new();
                    if !non_empty.is_empty() {
                        conditions.push(obj(name, json!({ "containsAny": non_empty })));
                    }
                    if has_empty {
                        conditions.push(obj(name, json!({ "isEmptyArray": true })));
                    }
                    Ok(Some(pick(conditions, "or")))
                }
                ("MULTI_SELECT", Op::DoesNotContain) => Ok(Some(json!({ "or": [
                    { "not": obj(name, json!({ "containsAny": non_empty })) },
                    obj(name, json!({ "isEmptyArray": true })),
                    obj(name, is_null()),
                ]}))),
                ("SELECT", Op::Is) => {
                    let mut conditions = Vec::new();
                    if !non_empty.is_empty() {
                        conditions.push(obj(name, json!({ "in": non_empty })));
                    }
                    if has_empty {
                        conditions.push(obj(name, is_null()));
                    }
                    Ok(Some(pick(conditions, "or")))
                }
                ("SELECT", Op::IsNot) => {
                    let mut conditions = Vec::new();
                    if !non_empty.is_empty() {
                        conditions.push(json!({ "not": obj(name, json!({ "in": non_empty })) }));
                    }
                    if has_empty {
                        conditions.push(json!({ "not": obj(name, is_null()) }));
                    }
                    Ok(Some(pick(conditions, "and")))
                }
                _ => Err(unknown_operand(operand, filter_type)),
            }
        }
        "ARRAY" => {
            let contains = json!({ "containsIlike": format!("%{}%", value) });
            match operand {
                Op::Contains => Ok(Some(obj(name, contains))),
                Op::DoesNotContain => Ok(Some(json!({ "not": obj(name, contains) }))),
                _ => Err(unknown_operand(operand, filter_type)),
            }
        }
        "ACTOR" => actor_filter(record_filter, field, deps),
        "EMAILS" => compute_gql_operation_filter_for_emails(record_filter, field).map(Some),
        "PHONES" => phones_filter(record_filter, name, sub_field_name),
        "BOOLEAN" => {
            // booleanFilterValueSchema.catch(false)
            let b = boolean_filter_value(record_filter.schema_input()).unwrap_or(false);
            Ok(Some(obj(name, json!({ "eq": b }))))
        }
        "UUID" => {
            let parsed = array_of_uuid_or_variable(record_filter.schema_input());
            let ids = if parsed.is_empty() {
                vec!["00000000-0000-4000-8000-000000000000".to_string()]
            } else {
                parsed
            };
            match operand {
                Op::Is => Ok(Some(obj(name, json!({ "in": ids })))),
                Op::IsNot => Ok(Some(json!({ "not": obj(name, json!({ "in": ids })) }))),
                _ => Err(unknown_operand(operand, filter_type)),
            }
        }
        _ => Err(ViewFilterError::Error("Unknown filter type".into())),
    }
}

/// `{ [key]: recordFilter.value }` (an `undefined` value leaves the key out, as `JSON` would).
fn raw(key: &str, value: &Nullish<String>) -> Value {
    match value {
        Nullish::Undefined => json!({}),
        Nullish::Null => obj(key, Value::Null),
        Nullish::Value(v) => obj(key, json!(v)),
    }
}

/// The `DATE` arm.
fn date_filter(
    record_filter: &RecordFilter,
    name: &str,
    deps: &RecordFilterValueDependencies,
    now: &NowContext<'_>,
) -> FilterResult {
    use ViewFilterOperand as Op;
    let operand = record_filter.operand;
    let as_error = |e: crate::relative_date_filters::RelativeDateError| match e {
        crate::relative_date_filters::RelativeDateError::Temporal(t) => ViewFilterError::from(t),
        other => ViewFilterError::Error(other.message().to_string()),
    };
    match operand {
        Op::IsRelative => {
            let relative = resolve_relative_date_filter_stringified(
                record_filter.value.value().map(|s| s.as_str()),
                now,
            )
            .map_err(as_error)?;
            let default =
                match resolve_date_filter("PAST_1_DAY", Op::IsRelative, now).map_err(as_error)? {
                    ResolvedDateFilterValue::Relative(r) => (r.start, r.end),
                    ResolvedDateFilterValue::Plain(p) => (p.clone(), p),
                    ResolvedDateFilterValue::Null => {
                        return Err(ViewFilterError::Error(
                            "Failed to resolve default date range".into(),
                        ))
                    }
                };
            let (start, end) = match relative {
                Some(r) => (r.start, r.end),
                None => default,
            };
            Ok(Some(range(name, start, end)))
        }
        Op::IsToday | Op::IsInPast | Op::IsInFuture => {
            let zone = deps.time_zone.as_deref().unwrap_or(now.default_time_zone);
            let today = now_plain_date_iso(now.now_epoch_ns, zone)?;
            let key = match operand {
                Op::IsInPast => "lt",
                Op::IsInFuture => "gte",
                _ => "eq",
            };
            Ok(Some(obj(name, obj(key, json!(today)))))
        }
        Op::IsAfter => Ok(Some(obj(name, raw("gte", &record_filter.value)))),
        Op::IsBefore => Ok(Some(obj(name, raw("lt", &record_filter.value)))),
        Op::Is => Ok(Some(obj(name, raw("eq", &record_filter.value)))),
        _ => Err(unknown_operand(operand, "DATE")),
    }
}

/// The `DATE_TIME` arm.
fn date_time_filter(
    record_filter: &RecordFilter,
    name: &str,
    deps: &RecordFilterValueDependencies,
    now: &NowContext<'_>,
) -> FilterResult {
    use ViewFilterOperand as Op;
    let operand = record_filter.operand;
    let as_error = |e: crate::relative_date_filters::RelativeDateError| match e {
        crate::relative_date_filters::RelativeDateError::Temporal(t) => ViewFilterError::from(t),
        other => ViewFilterError::Error(other.message().to_string()),
    };
    match operand {
        Op::IsRelative => {
            let value = record_filter
                .value
                .value()
                .map(|s| s.as_str())
                .unwrap_or("");
            let parsed =
                match resolve_date_time_filter(value, Op::IsRelative, now).map_err(as_error)? {
                    ResolvedDateTimeFilterValue::Relative(r) => r,
                    _ => {
                        return Err(ViewFilterError::Error(format!(
                            "Cannot parse relative date filter : \"{}\"",
                            record_filter.value_text()
                        )))
                    }
                };
            // `PAST_1_DAY;;${filterValueDependencies.timeZone}` (an absent zone prints "undefined")
            let default_value = format!(
                "PAST_1_DAY;;{}",
                deps.time_zone.as_deref().unwrap_or("undefined")
            );
            match resolve_date_time_filter(&default_value, Op::IsRelative, now).map_err(as_error)? {
                ResolvedDateTimeFilterValue::Relative(_) => {}
                _ => {
                    return Err(ViewFilterError::Error(
                        "Failed to resolve default date range".into(),
                    ))
                }
            }
            Ok(Some(range(
                name,
                instant_text(&parsed.start),
                instant_text(&parsed.end),
            )))
        }
        Op::IsToday | Op::IsInPast | Op::IsInFuture => {
            let zone = deps.time_zone.as_deref().unwrap_or(now.default_time_zone);
            let current = ZonedDateTime::now_in(now.now_epoch_ns, zone)?;
            match operand {
                Op::IsInPast | Op::IsInFuture => {
                    let rounded = Instant::of_zoned(&current)
                        .round_to_minute()?
                        .to_string_iso();
                    let key = if operand == Op::IsInPast { "lt" } else { "gt" };
                    Ok(Some(obj(name, obj(key, json!(rounded)))))
                }
                _ => Ok(Some(range(
                    name,
                    instant_text(&get_period_start(&current, DateTimePeriod::Day, None)?),
                    instant_text(&get_next_period_start(&current, DateTimePeriod::Day, None)?),
                ))),
            }
        }
        _ => {
            let value = match &record_filter.value {
                Nullish::Value(v) if !v.is_empty() => v.as_str(),
                _ => return Err(ViewFilterError::Error("Date filter is empty".into())),
            };
            if operand == Op::Is {
                let time_zone = deps.time_zone.as_deref().unwrap_or("UTC");
                let parsed =
                    plain_date_or_instant_filter_value(Some(Some(value))).map_err(|_| {
                        ViewFilterError::Error(format!(
                            "Cannot parse \"{}\" for DATE_TIME filter",
                            value
                        ))
                    })?;
                let plain = match parsed {
                    PlainDateOrInstant::Instant(i) => {
                        PlainDate::of_zoned(&i.to_zoned_date_time_iso(time_zone)?)?
                    }
                    PlainDateOrInstant::PlainDate(d) => d,
                };
                let zoned = plain.to_zoned_date_time(time_zone)?;
                let end = zoned.add(&Duration {
                    days: 1.0,
                    ..Duration::default()
                })?;
                return Ok(Some(range(name, instant_text(&zoned), instant_text(&end))));
            }
            let resolved = instant_filter_value(Some(Some(value))).map_err(ViewFilterError::Zod)?;
            match operand {
                Op::IsAfter => Ok(Some(obj(name, json!({ "gte": resolved.to_string_iso() })))),
                Op::IsBefore => Ok(Some(obj(name, json!({ "lt": resolved.to_string_iso() })))),
                _ => Err(unknown_operand(operand, "DATE_TIME")),
            }
        }
    }
}

/// The `ADDRESS` arm.
fn address_filter(
    record_filter: &RecordFilter,
    name: &str,
    sub_field_name: Option<&str>,
    value: &str,
) -> FilterResult {
    use ViewFilterOperand as Op;
    const ALL: [&str; 6] = [
        "addressStreet1",
        "addressStreet2",
        "addressCity",
        "addressState",
        "addressCountry",
        "addressPostcode",
    ];
    // DOES_NOT_CONTAIN without a sub-field lists the six parts with the postcode before the country
    const NEGATED: [&str; 6] = [
        "addressStreet1",
        "addressStreet2",
        "addressCity",
        "addressState",
        "addressPostcode",
        "addressCountry",
    ];
    let countries = || {
        array_of_strings_or_variables(record_filter.schema_input()).map_err(ViewFilterError::Zod)
    };
    match (record_filter.operand, sub_field_name) {
        (Op::Contains, None) => Ok(Some(json!({ "or": ALL
            .iter()
            .map(|s| sub(name, s, ilike(value)))
            .collect::<Vec<_>>() }))),
        (Op::Contains, Some("addressCountry")) => {
            let codes = countries()?;
            if codes.is_empty() {
                return Ok(Some(json!({})));
            }
            Ok(Some(sub(name, "addressCountry", json!({ "in": codes }))))
        }
        (Op::Contains, Some(s)) => Ok(Some(sub(name, s, ilike(value)))),
        (Op::DoesNotContain, None) => Ok(Some(json!({ "and": NEGATED
            .iter()
            .map(|s| json!({ "or": [{ "not": sub(name, s, ilike(value)) }, sub(name, s, is_null())] }))
            .collect::<Vec<_>>() }))),
        (Op::DoesNotContain, Some("addressCountry")) => {
            let codes = countries()?;
            if record_filter.value == Nullish::Value("[]".to_string()) || codes.is_empty() {
                return Ok(Some(json!({})));
            }
            Ok(Some(json!({ "or": [
                { "not": sub(name, "addressCountry", json!({ "in": codes })) },
                sub(name, "addressCountry", is_null()),
            ]})))
        }
        (Op::DoesNotContain, Some(s)) => Ok(Some(json!({ "or": [
            { "not": sub(name, s, ilike(value)) },
            sub(name, s, is_null()),
        ]}))),
        (operand, _) => Err(unknown_operand(operand, "ADDRESS")),
    }
}

/// The `ACTOR` arm.
fn actor_filter(
    record_filter: &RecordFilter,
    field: &FieldShared,
    deps: &RecordFilterValueDependencies,
) -> FilterResult {
    use ViewFilterOperand as Op;
    let name = field.name.as_str();
    let operand = record_filter.operand;
    let unknown = || {
        ViewFilterError::Error(format!(
            "Unknown operand {} for {} filter",
            operand.as_str(),
            field.label
        ))
    };
    let raw_sub = match &record_filter.sub_field_name {
        Nullish::Value(s) => Some(s.as_str()),
        _ => None,
    };
    if raw_sub == Some("source") {
        return match operand {
            Op::Is | Op::IsNot => {
                if record_filter.value == Nullish::Value("[]".to_string()) {
                    return Ok(None);
                }
                let value = match &record_filter.value {
                    Nullish::Value(v) => v.as_str(),
                    // unreachable: IS / IS_NOT expect a value (isRecordFilterValueValid)
                    _ => return Ok(None),
                };
                let sources = parse_actor_source_filter_value(value)?;
                let filter = sub(name, "source", json!({ "in": sources }));
                if operand == Op::Is {
                    return Ok(Some(filter));
                }
                // parsedSources.length === 0 (any JSON value: arrays and strings have a length, null throws)
                let empty = match &sources {
                    Value::Array(a) => a.is_empty(),
                    Value::String(s) => s.encode_utf16().count() == 0,
                    Value::Null => {
                        return Err(crate::view_filter_empty::read_property_error(
                            "null", "length",
                        ))
                    }
                    _ => false,
                };
                if empty {
                    return Ok(None);
                }
                Ok(Some(json!({ "not": filter })))
            }
            _ => Err(unknown()),
        };
    }
    if raw_sub == Some("workspaceMemberId") {
        let parsed = relation_value_or_catch(record_filter);
        let mut ids = parsed.selected_record_ids.clone();
        if parsed.is_current_workspace_member_selected == Some(true) {
            ids.extend(deps.current_workspace_member_id.clone());
        }
        if ids.is_empty() {
            return Ok(None);
        }
        return match operand {
            Op::Is => Ok(Some(sub(name, "workspaceMemberId", json!({ "in": ids })))),
            Op::IsNot => Ok(Some(json!({ "or": [
                { "not": sub(name, "workspaceMemberId", json!({ "in": ids })) },
                sub(name, "workspaceMemberId", is_null()),
            ]}))),
            _ => Err(unknown()),
        };
    }
    let text = record_filter.value_for_method("toLowerCase")?;
    let lowered = text.to_lowercase();
    let matching: Vec<&str> = FIELD_ACTOR_SOURCES
        .iter()
        .copied()
        .filter(|s| s.to_lowercase().contains(&lowered))
        .collect();
    let name_filter = sub(name, "name", ilike(text));
    let source_filter = sub(name, "source", json!({ "in": matching }));
    match operand {
        Op::Contains => {
            let mut items = vec![name_filter];
            if !matching.is_empty() {
                items.push(source_filter);
            }
            Ok(Some(json!({ "or": items })))
        }
        Op::DoesNotContain => {
            let mut items = vec![json!({ "not": name_filter })];
            if !matching.is_empty() {
                items.push(json!({ "not": source_filter }));
            }
            Ok(Some(json!({ "and": items })))
        }
        _ => Err(unknown()),
    }
}

/// `PHONE_FILTER_NON_SIGNIFICANT_CHARS = /(?!^)\+|[^0-9+]/g` removed: every character that is not an ASCII digit
/// or `+`, and every `+` except one at index 0. (The `regex` crate has no look-ahead; this is the same set.)
fn strip_phone_chars(text: &str) -> String {
    text.chars()
        .enumerate()
        .filter(|(i, c)| c.is_ascii_digit() || (*c == '+' && *i == 0))
        .map(|(_, c)| c)
        .collect()
}

/// The `PHONES` arm.
fn phones_filter(
    record_filter: &RecordFilter,
    name: &str,
    sub_field_name: Option<&str>,
) -> FilterResult {
    use ViewFilterOperand as Op;
    let operand = record_filter.operand;
    match sub_field_name {
        None => {
            let text = record_filter.value_for_method("trim")?;
            let value = strip_phone_chars(js_trim(text));
            // CONTAINS_DIGIT = /[0-9]/
            if !value.chars().any(|c| c.is_ascii_digit()) {
                return Ok(None);
            }
            match operand {
                Op::Contains => Ok(Some(json!({ "or": [
                    sub(name, "primaryPhoneNumber", ilike(&value)),
                    sub(name, "primaryPhoneCallingCode", ilike(&value)),
                    sub(name, "additionalPhones", like(&value)),
                ]}))),
                Op::DoesNotContain => Ok(Some(json!({ "and": [
                    { "not": sub(name, "primaryPhoneNumber", ilike(&value)) },
                    { "not": sub(name, "primaryPhoneCallingCode", ilike(&value)) },
                    { "or": [
                        { "not": sub(name, "additionalPhones", like(&value)) },
                        sub(name, "additionalPhones", is_null()),
                    ]},
                ]}))),
                _ => Err(unknown_operand(operand, "PHONES")),
            }
        }
        Some(s) => {
            let value = record_filter.value_text();
            match (s, operand) {
                ("additionalPhones", Op::Contains) => Ok(Some(
                    json!({ "or": [sub(name, "additionalPhones", like(&value))] }),
                )),
                ("additionalPhones", Op::DoesNotContain) => Ok(Some(json!({ "or": [
                    { "not": sub(name, "additionalPhones", like(&value)) },
                    sub(name, "additionalPhones", is_null()),
                ]}))),
                ("primaryPhoneNumber" | "primaryPhoneCallingCode", Op::Contains) => {
                    Ok(Some(sub(name, s, ilike(&value))))
                }
                ("primaryPhoneNumber" | "primaryPhoneCallingCode", Op::DoesNotContain) => {
                    Ok(Some(json!({ "not": sub(name, s, ilike(&value)) })))
                }
                ("additionalPhones" | "primaryPhoneNumber" | "primaryPhoneCallingCode", _) => {
                    Err(unknown_operand(operand, "PHONES"))
                }
                _ => Err(ViewFilterError::Error(format!(
                    "Unknown subfield {} for PHONES filter",
                    s
                ))),
            }
        }
    }
}

/// `computeGqlOperationFilterForEmails({recordFilter, correspondingFieldMetadataItem, subFieldName})`.
pub fn compute_gql_operation_filter_for_emails(
    record_filter: &RecordFilter,
    field: &FieldShared,
) -> Result<Value, ViewFilterError> {
    use ViewFilterOperand as Op;
    let name = field.name.as_str();
    let value = record_filter.value_text();
    let operand = record_filter.operand;
    let message = format!(
        "Unknown operand {} for {} filter",
        operand.as_str(),
        field.field_type
    );
    let primary = sub(name, "primaryEmail", ilike(&value));
    let additional = sub(name, "additionalEmails", ilike(&value));
    let additional_negated =
        json!({ "or": [{ "not": additional.clone() }, sub(name, "additionalEmails", is_null())] });
    match record_filter.sub_field() {
        Some("primaryEmail") => match operand {
            Op::Contains => Ok(primary),
            Op::DoesNotContain => Ok(json!({ "not": primary })),
            _ => Err(ViewFilterError::Error(message)),
        },
        Some("additionalEmails") => match operand {
            Op::Contains => Ok(additional),
            Op::DoesNotContain => Ok(additional_negated),
            _ => Err(ViewFilterError::custom(
                message,
                "UNKNOWN_OPERAND_FOR_FILTER",
            )),
        },
        Some(other) => Err(ViewFilterError::custom(
            format!("Unknown subfield name {}", other),
            "UNKNOWN_SUBFIELD_NAME",
        )),
        None => match operand {
            Op::Contains => Ok(json!({ "or": [primary, additional] })),
            Op::DoesNotContain => Ok(json!({ "and": [{ "not": primary }, additional_negated] })),
            _ => Err(ViewFilterError::Error(message)),
        },
    }
}

/// `computeGqlOperationFilterForLinks({recordFilter, correspondingFieldMetadataItem, subFieldName})`.
pub fn compute_gql_operation_filter_for_links(
    record_filter: &RecordFilter,
    field: &FieldShared,
) -> Result<Value, ViewFilterError> {
    use ViewFilterOperand as Op;
    let name = field.name.as_str();
    let value = record_filter.value_text();
    let operand = record_filter.operand;
    let message = format!(
        "Unknown operand {} for {} filter",
        operand.as_str(),
        field.field_type
    );
    let secondary = sub(name, "secondaryLinks", like(&value));
    let secondary_negated =
        json!({ "or": [{ "not": secondary.clone() }, sub(name, "secondaryLinks", is_null())] });
    match record_filter.sub_field() {
        Some(s @ ("primaryLinkLabel" | "primaryLinkUrl")) => match operand {
            Op::Contains => Ok(sub(name, s, ilike(&value))),
            Op::DoesNotContain => Ok(json!({ "not": sub(name, s, ilike(&value)) })),
            _ => Err(ViewFilterError::custom(
                message,
                "UNKNOWN_OPERAND_FOR_FILTER",
            )),
        },
        Some("secondaryLinks") => match operand {
            Op::Contains => Ok(secondary),
            Op::DoesNotContain => Ok(secondary_negated),
            _ => Err(ViewFilterError::Error(message)),
        },
        Some(other) => Err(ViewFilterError::Error(format!(
            "Unknown subfield name {}",
            other
        ))),
        None => match operand {
            Op::Contains => Ok(json!({ "or": [
                sub(name, "primaryLinkUrl", ilike(&value)),
                sub(name, "primaryLinkLabel", ilike(&value)),
                secondary,
            ]})),
            Op::DoesNotContain => Ok(json!({ "and": [
                { "not": sub(name, "primaryLinkLabel", ilike(&value)) },
                { "not": sub(name, "primaryLinkUrl", ilike(&value)) },
                secondary_negated,
            ]})),
            _ => Err(ViewFilterError::Error(message)),
        },
    }
}

/// How deep groups may nest before the port gives up. JS would recurse until the stack overflows (`RangeError:
/// Maximum call stack size exceeded`), which only a cycle through duplicated group ids can cause; Rust would abort,
/// so the recursion is bounded and answers with the same error class.
const MAX_GROUP_DEPTH: usize = 512;

/// `turnRecordFilterGroupsIntoGqlOperationFilter({filterValueDependencies, filters, fieldMetadataItemById,
/// recordFilterGroups, currentRecordFilterGroupId})`. `positionInRecordFilterGroup` is not read: filters and
/// sub-groups keep their array order (as upstream does).
pub fn turn_record_filter_groups_into_gql_operation_filter(
    filters: &[RecordFilter],
    field_metadata_item_by_id: &FieldMap,
    record_filter_groups: &[RecordFilterGroup],
    current_record_filter_group_id: Option<&str>,
    filter_value_dependencies: &RecordFilterValueDependencies,
    now: &NowContext<'_>,
) -> FilterResult {
    groups_at_depth(
        filters,
        field_metadata_item_by_id,
        record_filter_groups,
        current_record_filter_group_id,
        filter_value_dependencies,
        now,
        0,
    )
}

fn groups_at_depth(
    filters: &[RecordFilter],
    fields: &FieldMap,
    groups: &[RecordFilterGroup],
    current_id: Option<&str>,
    deps: &RecordFilterValueDependencies,
    now: &NowContext<'_>,
    depth: usize,
) -> FilterResult {
    if depth > MAX_GROUP_DEPTH {
        return Err(ViewFilterError::Range(
            "Maximum call stack size exceeded".into(),
        ));
    }
    let current_id = match current_id {
        Some(id) => id,
        None => return Ok(None),
    };
    let group = match groups.iter().find(|g| g.id == current_id) {
        Some(g) => g,
        None => return Ok(None),
    };
    let mut items = Vec::new();
    for f in filters
        .iter()
        .filter(|f| matches!(&f.record_filter_group_id, Nullish::Value(g) if g == current_id))
    {
        if let Some(v) = turn_record_filter_into_record_gql_operation_filter(f, fields, deps, now)?
        {
            items.push(v);
        }
    }
    for child in groups.iter().filter(
        |g| matches!(&g.parent_record_filter_group_id, Nullish::Value(p) if p == current_id),
    ) {
        if let Some(v) = groups_at_depth(
            filters,
            fields,
            groups,
            Some(&child.id),
            deps,
            now,
            depth + 1,
        )? {
            items.push(v);
        }
    }
    match group.logical_operator.as_str() {
        "AND" => Ok(Some(json!({ "and": items }))),
        "OR" => Ok(Some(json!({ "or": items }))),
        other => Err(ViewFilterError::Error(format!(
            "Unknown logical operator {}",
            other
        ))),
    }
}

/// `computeRecordGqlOperationFilter({fieldMetadataItems, recordFilters, recordFilterGroups,
/// filterValueDependencies})`: the filters outside any group, then the outermost group (the first group whose
/// parent id is falsy), combined with `and` when there are several; `{}` when nothing is left.
pub fn compute_record_gql_operation_filter(
    field_metadata_items: &[FieldShared],
    record_filters: &[RecordFilter],
    record_filter_groups: &[RecordFilterGroup],
    filter_value_dependencies: &RecordFilterValueDependencies,
    now: &NowContext<'_>,
) -> Result<Value, ViewFilterError> {
    let fields = FieldMap::new(field_metadata_items);
    let mut all = Vec::new();
    for f in record_filters
        .iter()
        .filter(|f| !f.record_filter_group_id.is_defined())
    {
        if let Some(v) = turn_record_filter_into_record_gql_operation_filter(
            f,
            &fields,
            filter_value_dependencies,
            now,
        )? {
            all.push(v);
        }
    }
    let outermost = record_filter_groups
        .iter()
        .find(|g| match &g.parent_record_filter_group_id {
            Nullish::Value(p) => p.is_empty(),
            _ => true,
        })
        .map(|g| g.id.as_str());
    if let Some(v) = turn_record_filter_groups_into_gql_operation_filter(
        record_filters,
        &fields,
        record_filter_groups,
        outermost,
        filter_value_dependencies,
        now,
    )? {
        all.push(v);
    }
    Ok(match all.len() {
        0 => json!({}),
        1 => all.remove(0),
        _ => json!({ "and": all }),
    })
}
