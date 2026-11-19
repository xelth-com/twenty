//! Q-055 tests: upstream's spec cases (one `#[test]` per upstream `it`, or per `it.each` table with every row
//! asserted) and the replay of the golden files `eck/contract/js-golden/tail-view-filter-*.json`.
#![cfg(test)]

use crate::relative_date_filters::NowContext;
use crate::tail_support::golden;
use crate::tail_support::{Nullish, ViewFilterOperand};
use crate::view_filter_empty::*;
use crate::view_filter_schemas::*;
use crate::view_filter_to_gql_filter::*;
use serde_json::{json, Value};
use std::collections::HashMap;

// ---------------------------------------------------------------------------------------------------------------
// golden replay
// ---------------------------------------------------------------------------------------------------------------

/// The golden document with every JSON number read exactly. serde_json without its `float_roundtrip` feature
/// (not enabled in this workspace) misreads some decimals by one ulp (`7e-300`, `123456789012345680000`), so the
/// number tokens are wrapped as strings before serde sees them and converted with Rust's correctly rounded
/// `str::parse::<f64>` afterwards.
fn precise_doc(text: &str) -> Value {
    let mut out = String::with_capacity(text.len() + text.len() / 4);
    let mut chars = text.chars().peekable();
    let mut in_string = false;
    while let Some(c) = chars.next() {
        if in_string {
            out.push(c);
            if c == '\\' {
                if let Some(n) = chars.next() {
                    out.push(n);
                }
            } else if c == '"' {
                in_string = false;
            }
        } else if c == '"' {
            in_string = true;
            out.push(c);
        } else if c == '-' || c.is_ascii_digit() {
            let mut token = String::from(c);
            while let Some(&n) = chars.peek() {
                if n.is_ascii_digit() || matches!(n, '.' | 'e' | 'E' | '+' | '-') {
                    token.push(n);
                    chars.next();
                } else {
                    break;
                }
            }
            out.push_str("{\"$num\":\"");
            out.push_str(&token);
            out.push_str("\"}");
        } else {
            out.push(c);
        }
    }
    fn restore(value: Value) -> Value {
        match value {
            Value::Object(map) => {
                if map.len() == 1 {
                    if let Some(Value::String(t)) = map.get("$num") {
                        if let Ok(i) = t.parse::<i64>() {
                            return json!(i);
                        }
                        let f: f64 = t.parse().expect("number token");
                        return serde_json::Number::from_f64(f)
                            .map(Value::Number)
                            .unwrap_or(Value::Null);
                    }
                }
                Value::Object(map.into_iter().map(|(k, v)| (k, restore(v))).collect())
            }
            Value::Array(items) => Value::Array(items.into_iter().map(restore).collect()),
            other => other,
        }
    }
    restore(serde_json::from_str(&out).expect("golden JSON"))
}

fn precise_rows(text: &str) -> Vec<Value> {
    precise_doc(text)["rows"].as_array().unwrap().clone()
}

/// Numbers compared as doubles (serde keeps `5` and `5.0` apart), tagged `undefined` properties removed.
fn normalize(value: &Value) -> Value {
    match golden::strip_undefined(value) {
        Value::Number(n) => serde_json::Number::from_f64(n.as_f64().unwrap_or(f64::NAN))
            .map(Value::Number)
            .unwrap_or(Value::Null),
        Value::Array(items) => Value::Array(items.iter().map(normalize).collect()),
        Value::Object(map) => {
            Value::Object(map.iter().map(|(k, v)| (k.clone(), normalize(v))).collect())
        }
        other => other,
    }
}

fn fixtures(doc: &Value) -> HashMap<String, Vec<FieldShared>> {
    let mut out = HashMap::new();
    if let Some(map) = doc["fixtures"].as_object() {
        for (k, v) in map {
            out.insert(
                k.clone(),
                v.as_array()
                    .unwrap()
                    .iter()
                    .map(FieldShared::from_json)
                    .collect(),
            );
        }
    }
    out
}

fn nullish(input: &Value, key: &str) -> Nullish<String> {
    match golden::get(input, key) {
        None => Nullish::Undefined,
        Some(Value::Null) => Nullish::Null,
        Some(v) => Nullish::Value(v.as_str().unwrap().to_string()),
    }
}

fn schema_input<'a>(input: &'a Value, key: &str) -> Option<Option<&'a str>> {
    match golden::get(input, key) {
        None => None,
        Some(Value::Null) => Some(None),
        Some(v) => Some(v.as_str()),
    }
}

fn zod_issues_match(expected: &Value, failure: &ZodFailure) -> bool {
    let issues = expected.as_array().unwrap();
    issues.len() == failure.issues.len()
        && issues.iter().zip(&failure.issues).all(|(e, a)| {
            e["code"] == json!(a.code) && (!a.comparable || e["message"] == json!(a.message))
        })
}

/// Compare a result with a row: `Ok(None)` is the tagged undefined.
fn matches_row(row: &Value, result: &Result<Option<Value>, ViewFilterError>) -> bool {
    match (row.get("output"), row.get("throws"), result) {
        (Some(expected), None, Ok(actual)) => {
            let actual = actual.clone().unwrap_or(json!({"$js": "undefined"}));
            normalize(expected) == normalize(&actual)
        }
        (None, Some(t), Err(e)) => {
            if t["class"] != json!(e.class()) {
                return false;
            }
            match e {
                ViewFilterError::Zod(f) => zod_issues_match(&t["issues"], f),
                ViewFilterError::Syntax(_) => true,
                _ => {
                    t["message"] == json!(e.message())
                        && (t["code"].is_null() || t["code"] == json!(e.code()))
                }
            }
        }
        _ => false,
    }
}

struct Tally {
    name: &'static str,
    replayed: usize,
    optional_passed: usize,
    optional_failed: usize,
    failures: Vec<String>,
}

impl Tally {
    fn new(name: &'static str) -> Tally {
        Tally {
            name,
            replayed: 0,
            optional_passed: 0,
            optional_failed: 0,
            failures: Vec::new(),
        }
    }

    fn record(&mut self, index: usize, row: &Value, ok: bool, actual: String) {
        if row.get("optional").and_then(|o| o.as_bool()) == Some(true) {
            if ok {
                self.optional_passed += 1;
            } else {
                self.optional_failed += 1;
                // an optional row may only fail on the documented window of the zone table
                if !actual.contains("covers 1970-01-01 to 2100-01-01 only") {
                    self.failures.push(format!(
                        "optional row {} failed outside the window: {}",
                        index, actual
                    ));
                }
            }
            return;
        }
        self.replayed += 1;
        if !ok && self.failures.len() < 15 {
            self.failures.push(format!(
                "row {}: input {} expected {} {} got {}",
                index,
                row["input"],
                row.get("output").cloned().unwrap_or(Value::Null),
                row.get("throws").cloned().unwrap_or(Value::Null),
                actual
            ));
        }
    }

    fn finish(&self, expected_replayed: usize, expected_optional: usize) {
        eprintln!(
            "{}: replayed {}, optional {} (passed {}, failed {})",
            self.name,
            self.replayed,
            self.optional_passed + self.optional_failed,
            self.optional_passed,
            self.optional_failed
        );
        assert!(
            self.failures.is_empty(),
            "{}:\n{}",
            self.name,
            self.failures.join("\n")
        );
        assert_eq!(
            self.replayed, expected_replayed,
            "{}: replayed rows",
            self.name
        );
        assert_eq!(
            self.optional_passed + self.optional_failed,
            expected_optional,
            "{}: optional rows",
            self.name
        );
    }
}

fn show(result: &Result<Option<Value>, ViewFilterError>) -> String {
    match result {
        Ok(v) => format!("{:?}", v),
        Err(e) => format!("{} [{:?}]", e, e),
    }
}

fn now_of(input: &Value) -> (i128, String) {
    (
        golden::number(&input["nowMs"]) as i128 * 1_000_000,
        input["systemTz"].as_str().unwrap().to_string(),
    )
}

fn replay_main(text: &str, name: &'static str) -> Tally {
    let doc: Value = precise_doc(text);
    let fixtures = fixtures(&doc);
    let maps: HashMap<&String, FieldMap> = fixtures
        .iter()
        .map(|(k, v)| (k, FieldMap::new(v)))
        .collect();
    let mut tally = Tally::new(name);
    for (i, row) in precise_rows(text).iter().enumerate() {
        let input = &row["input"];
        let fields = &maps[&row["fixture"].as_str().unwrap().to_string()];
        let record_filter = RecordFilter::from_json(&input["recordFilter"]).unwrap();
        let deps = RecordFilterValueDependencies::from_json(&input["filterValueDependencies"]);
        let (ns, tz) = now_of(input);
        let now = NowContext {
            now_epoch_ns: ns,
            default_time_zone: &tz,
        };
        let result = turn_record_filter_into_record_gql_operation_filter(
            &record_filter,
            fields,
            &deps,
            &now,
        );
        tally.record(i, row, matches_row(row, &result), show(&result));
    }
    tally
}

#[test]
fn golden_tail_view_filter_main() {
    replay_main(
        include_str!("../../../contract/js-golden/tail-view-filter-main.json"),
        "main",
    )
    .finish(2969, 0);
}

#[test]
fn golden_tail_view_filter_main2() {
    replay_main(
        include_str!("../../../contract/js-golden/tail-view-filter-main2.json"),
        "main2",
    )
    .finish(2968, 0);
}

#[test]
fn golden_tail_view_filter_dates() {
    replay_main(
        include_str!("../../../contract/js-golden/tail-view-filter-dates.json"),
        "dates",
    )
    .finish(4603, 409);
}

#[test]
fn golden_tail_view_filter_compose() {
    let text = include_str!("../../../contract/js-golden/tail-view-filter-compose.json");
    let doc: Value = precise_doc(text);
    let fixtures = fixtures(&doc);
    let mut tally = Tally::new("compose");
    for (i, row) in precise_rows(text).iter().enumerate() {
        let input = &row["input"];
        let fields = &fixtures[row["fixture"].as_str().unwrap()];
        let deps = RecordFilterValueDependencies::from_json(&input["filterValueDependencies"]);
        let (ns, tz) = now_of(input);
        let now = NowContext {
            now_epoch_ns: ns,
            default_time_zone: &tz,
        };
        let groups: Vec<RecordFilterGroup> = input["recordFilterGroups"]
            .as_array()
            .unwrap()
            .iter()
            .map(RecordFilterGroup::from_json)
            .collect();
        let result = match row["function"].as_str().unwrap() {
            "computeRecordGqlOperationFilter" => {
                let filters: Vec<RecordFilter> = input["recordFilters"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|f| RecordFilter::from_json(f).unwrap())
                    .collect();
                compute_record_gql_operation_filter(fields, &filters, &groups, &deps, &now)
                    .map(Some)
            }
            _ => {
                let filters: Vec<RecordFilter> = input["filters"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|f| RecordFilter::from_json(f).unwrap())
                    .collect();
                let current =
                    golden::get(input, "currentRecordFilterGroupId").and_then(|v| v.as_str());
                turn_record_filter_groups_into_gql_operation_filter(
                    &filters,
                    &FieldMap::new(fields),
                    &groups,
                    current,
                    &deps,
                    &now,
                )
            }
        };
        tally.record(i, row, matches_row(row, &result), show(&result));
    }
    tally.finish(685, 0);
}

#[test]
fn golden_tail_view_filter_helpers() {
    let text = include_str!("../../../contract/js-golden/tail-view-filter-helpers.json");
    let mut tally = Tally::new("helpers");
    for (i, row) in precise_rows(text).iter().enumerate() {
        let input = &row["input"];
        let record_filter = || RecordFilter::from_json(&input["recordFilter"]).unwrap();
        let num = |key: &str| golden::number(&input[key]);
        let result: Result<Option<Value>, ViewFilterError> = match row["function"].as_str().unwrap()
        {
            "isRecordFilterValueValid" => Ok(Some(json!(is_record_filter_value_valid(
                ViewFilterOperand::parse(input["operand"].as_str().unwrap()).unwrap(),
                &nullish(input, "value"),
            )))),
            "getEmptyRecordGqlOperationFilter" => get_empty_record_gql_operation_filter(
                ViewFilterOperand::parse(input["operand"].as_str().unwrap()).unwrap(),
                &FieldShared::from_json(&input["correspondingField"]),
                &record_filter(),
            )
            .map(Some),
            "computeEmptyGqlOperationFilterForMorphRelation" => {
                compute_empty_gql_operation_filter_for_morph_relation(&FieldShared::from_json(
                    &input["correspondingField"],
                ))
                .map(Some)
            }
            "computeEmptyGqlOperationFilterForEmails" => {
                compute_empty_gql_operation_filter_for_emails(
                    &record_filter(),
                    input["field"]["name"].as_str().unwrap(),
                )
                .map(Some)
            }
            "computeEmptyGqlOperationFilterForLinks" => {
                compute_empty_gql_operation_filter_for_links(
                    &record_filter(),
                    input["field"]["name"].as_str().unwrap(),
                )
                .map(Some)
            }
            "generateILikeFiltersForCompositeFields" => {
                let subs: Vec<&str> = input["subFields"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|s| s.as_str().unwrap())
                    .collect();
                Ok(Some(json!(generate_ilike_filters_for_composite_fields(
                    input["filterString"].as_str().unwrap(),
                    input["baseFieldName"].as_str().unwrap(),
                    &subs,
                    golden::get(input, "emptyCheck")
                        .and_then(|v| v.as_bool())
                        .unwrap_or(false),
                ))))
            }
            "convertRatingToRatingValue" => {
                Ok(Some(json!(convert_rating_to_rating_value(num("rating")))))
            }
            "convertGreaterThanOrEqualRatingToArrayOfRatingValues" => Ok(Some(json!(
                convert_greater_than_or_equal_rating_to_array_of_rating_values(num("value"))
            ))),
            "convertLessThanOrEqualRatingToArrayOfRatingValues" => Ok(Some(json!(
                convert_less_than_or_equal_rating_to_array_of_rating_values(num("value"))
            ))),
            "convertCurrencyAmountToCurrencyMicros" => Ok(Some(js_number_value(
                convert_currency_amount_to_currency_micros(num("amount")),
            ))),
            other => panic!("unknown function {}", other),
        };
        tally.record(i, row, matches_row(row, &result), show(&result));
    }
    tally.finish(1652, 0);
}

fn safe<T>(result: Result<T, ZodFailure>, data: impl Fn(T) -> Value) -> Result<Value, ZodFailure> {
    result.map(data)
}

fn temporal_json(value: PlainDateOrInstant) -> Value {
    match value {
        PlainDateOrInstant::Instant(i) => json!({ "instant": i.to_string_iso() }),
        PlainDateOrInstant::PlainDate(d) => {
            json!({ "plainDate": d.to_string_iso(), "calendar": d.calendar })
        }
    }
}

#[test]
fn golden_tail_view_filter_schemas() {
    let text = include_str!("../../../contract/js-golden/tail-view-filter-schemas.json");
    let mut tally = Tally::new("schemas");
    for (i, row) in precise_rows(text).iter().enumerate() {
        let input = &row["input"];
        let value = schema_input(input, "value");
        let function = row["function"].as_str().unwrap();
        if function == "arrayOfUuidOrVariableSchema" {
            let result = Ok(Some(json!(array_of_uuid_or_variable(value))));
            tally.record(i, row, matches_row(row, &result), show(&result));
            continue;
        }
        let parsed: Result<Value, ZodFailure> = match function {
            "arrayOfStringsOrVariablesSchema" => {
                safe(array_of_strings_or_variables(value), |v| json!(v))
            }
            "jsonRelationFilterValueSchema" => {
                safe(json_relation_filter_value(value), |v| v.to_json())
            }
            "numericFilterValueSchema" => safe(numeric_filter_value(value), js_number_value),
            "booleanFilterValueSchema" => safe(boolean_filter_value(value), |v| json!(v)),
            "actorSourceFilterValueSchema" => safe(actor_source_filter_value(value), |v| json!(v)),
            "instantFilterValueSchema" => safe(instant_filter_value(value), |v| {
                temporal_json(PlainDateOrInstant::Instant(v))
            }),
            "plainDateFilterValueSchema" => safe(plain_date_filter_value(value), |v| {
                temporal_json(PlainDateOrInstant::PlainDate(v))
            }),
            "plainDateOrInstantFilterValueSchema" => {
                safe(plain_date_or_instant_filter_value(value), temporal_json)
            }
            other => panic!("unknown function {}", other),
        };
        let expected = &row["output"];
        let ok = match (&parsed, expected["success"].as_bool().unwrap()) {
            (Ok(data), true) => normalize(&expected["data"]) == normalize(data),
            (Err(f), false) => zod_issues_match(&expected["issues"], f),
            _ => false,
        };
        tally.record(i, row, ok, format!("{:?}", parsed));
    }
    tally.finish(5946, 0);
}

// ---------------------------------------------------------------------------------------------------------------
// upstream spec cases
// ---------------------------------------------------------------------------------------------------------------

/// The specs do not fake the clock; their date assertions are shape-only, so any fixed `now` reproduces them.
const SPEC_NOW_NS: i128 = 1_710_504_000_000_000_000; // 2024-03-15T12:00:00Z
const UUID1: &str = "550e8400-e29b-41d4-a716-446655440000";
const UUID2: &str = "11111111-1111-4111-8111-111111111111";

fn spec_now() -> NowContext<'static> {
    NowContext {
        now_epoch_ns: SPEC_NOW_NS,
        default_time_zone: "UTC",
    }
}

fn fields_of(value: Value) -> Vec<FieldShared> {
    value
        .as_array()
        .unwrap()
        .iter()
        .map(FieldShared::from_json)
        .collect()
}

/// `fields` of turnRecordFilterIntoGqlOperationFilter.test.ts lines 8-160.
fn spec_fields() -> Vec<FieldShared> {
    let f = |id: &str, name: &str, t: &str, label: &str| json!({ "id": id, "name": name, "type": t, "label": label });
    let mut fields = vec![
        f("f-text", "name", "TEXT", "Name"),
        f("f-number", "amount", "NUMBER", "Amount"),
        f("f-date", "createdAt", "DATE", "Created At"),
        f("f-datetime", "updatedAt", "DATE_TIME", "Updated At"),
        f("f-select", "status", "SELECT", "Status"),
        f("f-multiselect", "tags", "MULTI_SELECT", "Tags"),
        f("f-rating", "rating", "RATING", "Rating"),
        f("f-relation", "company", "RELATION", "Company"),
        f(
            "f-relation-account-owner",
            "accountOwner",
            "RELATION",
            "Account Owner",
        ),
        json!({ "id": "f-morph-relation", "name": "target", "type": "MORPH_RELATION", "label": "Target", "morphRelations": [
            { "type": "MANY_TO_ONE", "targetObjectMetadata": { "id": "o-person", "nameSingular": "person", "namePlural": "people" } },
            { "type": "MANY_TO_ONE", "targetObjectMetadata": { "id": "o-company", "nameSingular": "company", "namePlural": "companies" } },
        ]}),
        f("f-bool", "isActive", "BOOLEAN", "Is Active"),
        f("f-rawjson", "metadata", "RAW_JSON", "Metadata"),
        f("f-files", "attachments", "FILES", "Attachments"),
        f("f-tsvector", "search", "TS_VECTOR", "Search"),
        f("f-currency", "revenue", "CURRENCY", "Revenue"),
        f("f-fullname", "fullName", "FULL_NAME", "Full Name"),
        f("f-address", "location", "ADDRESS", "Location"),
        f("f-actor", "actor", "ACTOR", "Actor"),
        f("f-phones", "phone", "PHONES", "Phone"),
        f("f-emails", "email", "EMAILS", "Email"),
        f("f-links", "website", "LINKS", "Website"),
        f("f-array", "items", "ARRAY", "Items"),
        f("f-uuid", "recordId", "UUID", "Record ID"),
    ];
    fields.retain(|_| true);
    fields_of(Value::Array(fields))
}

/// `makeFilter(fieldMetadataId, operand, value, type, subFieldName)` (the `type` is not read by the code).
fn make_filter(id: &str, operand: &str, value: &str, sub_field_name: Option<&str>) -> RecordFilter {
    let mut f = json!({ "fieldMetadataId": id, "operand": operand, "value": value });
    if let Some(s) = sub_field_name {
        f["subFieldName"] = json!(s);
    }
    RecordFilter::from_json(&f).unwrap()
}

fn spec_deps() -> RecordFilterValueDependencies {
    RecordFilterValueDependencies::from_json(&json!({ "timeZone": "UTC" }))
}

fn turn(
    filter: &RecordFilter,
    fields: &[FieldShared],
    deps: &RecordFilterValueDependencies,
) -> Option<Value> {
    turn_record_filter_into_record_gql_operation_filter(
        filter,
        &FieldMap::new(fields),
        deps,
        &spec_now(),
    )
    .unwrap()
}

fn spec_turn(id: &str, operand: &str, value: &str, sub_field_name: Option<&str>) -> Option<Value> {
    turn(
        &make_filter(id, operand, value, sub_field_name),
        &spec_fields(),
        &spec_deps(),
    )
}

/// `expect(result).toHaveProperty('a.b')`.
fn has_path(value: &Option<Value>, path: &str) -> bool {
    let mut current = match value {
        Some(v) => v,
        None => return false,
    };
    for key in path.split('.') {
        match current.get(key) {
            Some(v) => current = v,
            None => return false,
        }
    }
    true
}

#[test]
fn spec_turn_record_filter_basics_text_number() {
    // 'should return undefined when field metadata is not found'
    assert_eq!(spec_turn("nonexistent", "CONTAINS", "x", None), None);
    // 'should return undefined when value is empty for non-emptiness operand'
    assert_eq!(spec_turn("f-text", "CONTAINS", "", None), None);
    // TEXT filter
    assert_eq!(
        spec_turn("f-text", "CONTAINS", "test", None),
        Some(json!({ "name": { "ilike": "%test%" } }))
    );
    assert_eq!(
        spec_turn("f-text", "DOES_NOT_CONTAIN", "test", None),
        Some(json!({ "not": { "name": { "ilike": "%test%" } } }))
    );
    assert_eq!(
        spec_turn("f-text", "IS", "test", None),
        Some(json!({ "name": { "eq": "test" } }))
    );
    assert_eq!(
        spec_turn("f-text", "IS_NOT", "test", None),
        Some(json!({ "or": [{ "name": { "neq": "test" } }, { "name": { "is": "NULL" } }] }))
    );
    // NUMBER filter
    assert_eq!(
        spec_turn("f-number", "IS", "42", None),
        Some(json!({ "amount": { "eq": 42 } }))
    );
    assert_eq!(
        spec_turn("f-number", "IS_NOT", "42", None),
        Some(json!({ "amount": { "neq": 42 } }))
    );
    assert_eq!(
        spec_turn("f-number", "GREATER_THAN_OR_EQUAL", "10", None),
        Some(json!({ "amount": { "gte": 10 } }))
    );
    assert_eq!(
        spec_turn("f-number", "LESS_THAN_OR_EQUAL", "100", None),
        Some(json!({ "amount": { "lte": 100 } }))
    );
}

#[test]
fn spec_turn_record_filter_dates() {
    // DATE filter
    assert_eq!(
        spec_turn("f-date", "IS_AFTER", "2024-03-15", None),
        Some(json!({ "createdAt": { "gte": "2024-03-15" } }))
    );
    assert_eq!(
        spec_turn("f-date", "IS_BEFORE", "2024-03-15", None),
        Some(json!({ "createdAt": { "lt": "2024-03-15" } }))
    );
    assert_eq!(
        spec_turn("f-date", "IS", "2024-03-15", None),
        Some(json!({ "createdAt": { "eq": "2024-03-15" } }))
    );
    assert!(has_path(
        &spec_turn("f-date", "IS_IN_PAST", "", None),
        "createdAt.lt"
    ));
    assert!(has_path(
        &spec_turn("f-date", "IS_IN_FUTURE", "", None),
        "createdAt.gte"
    ));
    assert!(has_path(
        &spec_turn("f-date", "IS_TODAY", "", None),
        "createdAt.eq"
    ));
    assert!(has_path(
        &spec_turn("f-date", "IS_RELATIVE", "PAST_7_DAY", None),
        "and"
    ));
    // DATE_TIME filter
    assert!(has_path(
        &spec_turn("f-datetime", "IS_AFTER", "2024-03-15T10:00:00Z", None),
        "updatedAt.gte"
    ));
    assert!(has_path(
        &spec_turn("f-datetime", "IS_BEFORE", "2024-03-15T10:00:00Z", None),
        "updatedAt.lt"
    ));
    assert!(has_path(
        &spec_turn("f-datetime", "IS", "2024-03-15T10:00:00Z", None),
        "and"
    ));
    assert!(has_path(
        &spec_turn("f-datetime", "IS_IN_PAST", "", None),
        "updatedAt.lt"
    ));
    assert!(has_path(
        &spec_turn("f-datetime", "IS_IN_FUTURE", "", None),
        "updatedAt.gt"
    ));
    assert!(has_path(
        &spec_turn("f-datetime", "IS_TODAY", "", None),
        "and"
    ));
    assert!(has_path(
        &spec_turn("f-datetime", "IS_RELATIVE", "PAST_7_DAY;;UTC;;", None),
        "and"
    ));
}

#[test]
fn spec_turn_record_filter_rating_boolean_select() {
    // RATING filter
    assert!(has_path(
        &spec_turn("f-rating", "IS", "3", None),
        "rating.eq"
    ));
    assert!(has_path(
        &spec_turn("f-rating", "GREATER_THAN_OR_EQUAL", "3", None),
        "rating.in"
    ));
    assert!(has_path(
        &spec_turn("f-rating", "LESS_THAN_OR_EQUAL", "3", None),
        "rating.in"
    ));
    assert_eq!(
        spec_turn("f-rating", "IS_NOT", "3", None),
        Some(json!({ "not": { "rating": { "eq": "RATING_3" } } }))
    );
    // BOOLEAN filter
    assert_eq!(
        spec_turn("f-bool", "IS", "true", None),
        Some(json!({ "isActive": { "eq": true } }))
    );
    assert_eq!(
        spec_turn("f-bool", "IS", "false", None),
        Some(json!({ "isActive": { "eq": false } }))
    );
    // SELECT filter
    assert!(has_path(
        &spec_turn("f-select", "IS", "[\"ACTIVE\",\"PENDING\"]", None),
        "status.in"
    ));
    assert!(has_path(
        &spec_turn("f-select", "IS_NOT", "[\"ACTIVE\"]", None),
        "not"
    ));
    // MULTI_SELECT filter
    assert!(has_path(
        &spec_turn("f-multiselect", "CONTAINS", "[\"TAG1\",\"TAG2\"]", None),
        "tags.containsAny"
    ));
    assert!(has_path(
        &spec_turn("f-multiselect", "DOES_NOT_CONTAIN", "[\"TAG1\"]", None),
        "or"
    ));
}

#[test]
fn spec_turn_record_filter_relation() {
    let ids = format!("[\"{}\"]", UUID1);
    // 'should handle IS operand'
    assert_eq!(
        spec_turn("f-relation", "IS", &ids, None),
        Some(json!({ "companyId": { "in": [UUID1] } }))
    );
    // 'should handle IS_NOT operand'
    assert_eq!(
        spec_turn("f-relation", "IS_NOT", &ids, None),
        Some(
            json!({ "or": [{ "not": { "companyId": { "in": [UUID1] } } }, { "companyId": { "is": "NULL" } }] })
        )
    );
    // 'should match any morph target join column for IS operand'
    assert_eq!(
        spec_turn("f-morph-relation", "IS", &ids, None),
        Some(
            json!({ "or": [{ "targetPersonId": { "in": [UUID1] } }, { "targetCompanyId": { "in": [UUID1] } }] })
        )
    );
    // 'should exclude the selected records from every morph target join column for IS_NOT operand'
    assert_eq!(
        spec_turn("f-morph-relation", "IS_NOT", &ids, None),
        Some(json!({ "and": [
            { "or": [{ "not": { "targetPersonId": { "in": [UUID1] } } }, { "targetPersonId": { "is": "NULL" } }] },
            { "or": [{ "not": { "targetCompanyId": { "in": [UUID1] } } }, { "targetCompanyId": { "is": "NULL" } }] },
        ]}))
    );
    let current = json!({ "selectedRecordIds": [], "isCurrentRecordSelected": true }).to_string();
    let deps = RecordFilterValueDependencies::from_json(
        &json!({ "timeZone": "UTC", "currentRecord": { "id": UUID2, "objectMetadataNameSingular": "person" } }),
    );
    // 'should resolve programmatic current-record morph relation-table filters to every target join column'
    assert_eq!(
        turn(
            &make_filter("f-morph-relation", "IS", &current, None),
            &spec_fields(),
            &deps
        ),
        Some(
            json!({ "or": [{ "targetPersonId": { "in": [UUID2] } }, { "targetCompanyId": { "in": [UUID2] } }] })
        )
    );
    // 'should use its own join column for a morph relation target without morph relations'
    let mut without = spec_fields();
    without.push(FieldShared::from_json(
        &json!({ "id": "f-morph-relation", "name": "target", "type": "MORPH_RELATION", "label": "Target" }),
    ));
    assert_eq!(
        turn(
            &make_filter("f-morph-relation", "IS", &current, None),
            &without,
            &deps
        ),
        Some(json!({ "targetId": { "in": [UUID2] } }))
    );
}

#[test]
fn spec_turn_record_filter_raw_json_files_vector_currency() {
    assert_eq!(
        spec_turn("f-rawjson", "CONTAINS", "test", None),
        Some(json!({ "metadata": { "ilike": "%test%" } }))
    );
    assert_eq!(
        spec_turn("f-rawjson", "DOES_NOT_CONTAIN", "test", None),
        Some(
            json!({ "or": [{ "not": { "metadata": { "ilike": "%test%" } } }, { "metadata": { "is": "NULL" } }] })
        )
    );
    assert_eq!(
        spec_turn("f-files", "CONTAINS", "doc", None),
        Some(json!({ "attachments": { "ilike": "%doc%" } }))
    );
    assert_eq!(
        spec_turn("f-files", "DOES_NOT_CONTAIN", "doc", None),
        Some(
            json!({ "or": [{ "not": { "attachments": { "ilike": "%doc%" } } }, { "attachments": { "is": "NULL" } }] })
        )
    );
    assert_eq!(
        spec_turn("f-tsvector", "VECTOR_SEARCH", "hello world", None),
        Some(json!({ "search": { "search": "hello world" } }))
    );
    // CURRENCY filter
    assert!(has_path(
        &spec_turn(
            "f-currency",
            "GREATER_THAN_OR_EQUAL",
            "1000",
            Some("amountMicros")
        ),
        "revenue"
    ));
    assert_eq!(
        spec_turn("f-currency", "IS_NOT", "1000", Some("amountMicros")),
        Some(json!({ "revenue": { "amountMicros": { "neq": 1000000000 } } }))
    );
    assert_eq!(
        spec_turn("f-currency", "IS", "2.01", Some("amountMicros")),
        Some(json!({ "revenue": { "amountMicros": { "eq": 2010000 } } }))
    );
    assert_eq!(
        spec_turn("f-currency", "IS_NOT", "4.03", Some("amountMicros")),
        Some(json!({ "revenue": { "amountMicros": { "neq": 4030000 } } }))
    );
    // 'should convert a decimal amount to integer micros for range operands'
    assert_eq!(
        spec_turn(
            "f-currency",
            "LESS_THAN_OR_EQUAL",
            "2.01",
            Some("amountMicros")
        ),
        Some(json!({ "revenue": { "amountMicros": { "lte": 2010000 } } }))
    );
    assert_eq!(
        spec_turn(
            "f-currency",
            "GREATER_THAN_OR_EQUAL",
            "4.03",
            Some("amountMicros")
        ),
        Some(json!({ "revenue": { "amountMicros": { "gte": 4030000 } } }))
    );
}

#[test]
fn spec_turn_record_filter_composites() {
    assert!(has_path(
        &spec_turn("f-fullname", "CONTAINS", "John", None),
        "or"
    ));
    assert!(has_path(
        &spec_turn("f-address", "CONTAINS", "Paris", None),
        "or"
    ));
    // ACTOR filter
    assert_eq!(
        spec_turn("f-actor", "CONTAINS", "api", None),
        Some(
            json!({ "or": [{ "actor": { "name": { "ilike": "%api%" } } }, { "actor": { "source": { "in": ["API"] } } }] })
        )
    );
    let no_match = spec_turn("f-actor", "CONTAINS", "xyz123", None);
    assert_eq!(
        no_match,
        Some(json!({ "or": [{ "actor": { "name": { "ilike": "%xyz123%" } } }] }))
    );
    let text = serde_json::to_string(&no_match).unwrap();
    assert!(!text.contains("[]") && !text.contains("{}"));
    assert_eq!(
        spec_turn("f-actor", "DOES_NOT_CONTAIN", "api", None),
        Some(json!({ "and": [
            { "not": { "actor": { "name": { "ilike": "%api%" } } } },
            { "not": { "actor": { "source": { "in": ["API"] } } } },
        ]}))
    );
    let no_match = spec_turn("f-actor", "DOES_NOT_CONTAIN", "xyz123", None);
    assert_eq!(
        no_match,
        Some(json!({ "and": [{ "not": { "actor": { "name": { "ilike": "%xyz123%" } } } }] }))
    );
    let text = serde_json::to_string(&no_match).unwrap();
    assert!(!text.contains("[]") && !text.contains("{}"));
    // PHONES / EMAILS / LINKS / ARRAY / UUID
    assert!(spec_turn("f-phones", "CONTAINS", "555", Some("primaryPhoneNumber")).is_some());
    assert!(spec_turn(
        "f-emails",
        "CONTAINS",
        "test@example.com",
        Some("primaryEmail")
    )
    .is_some());
    assert!(spec_turn("f-links", "CONTAINS", "example.com", Some("primaryLinkUrl")).is_some());
    assert!(spec_turn("f-array", "CONTAINS", "[\"item1\"]", None).is_some());
    assert!(has_path(
        &spec_turn("f-array", "DOES_NOT_CONTAIN", "[\"item1\"]", None),
        "not"
    ));
    let ids = format!("[\"{}\"]", UUID1);
    assert!(has_path(
        &spec_turn("f-uuid", "IS", &ids, None),
        "recordId.in"
    ));
    assert_eq!(
        spec_turn("f-uuid", "IS_NOT", &ids, None),
        Some(json!({ "not": { "recordId": { "in": [UUID1] } } }))
    );
}

fn with_target(mut filter: RecordFilter, target: &str) -> RecordFilter {
    filter.relation_target_field_metadata_id = Nullish::Value(target.to_string());
    filter
}

#[test]
fn spec_turn_record_filter_relation_traversal() {
    let fields = spec_fields();
    let deps = spec_deps();
    // 'should nest filter under source field name when target field is set'
    assert_eq!(
        turn(
            &with_target(
                make_filter("f-relation", "CONTAINS", "Acme", None),
                "f-text"
            ),
            &fields,
            &deps
        ),
        Some(json!({ "company": { "name": { "ilike": "%Acme%" } } }))
    );
    // 'should return undefined when target field is not found'
    assert_eq!(
        turn(
            &with_target(
                make_filter("f-relation", "CONTAINS", "Acme", None),
                "nonexistent-target"
            ),
            &fields,
            &deps
        ),
        None
    );
    // 'should apply IS_EMPTY against the target field, not the relation FK'
    assert_eq!(
        turn(
            &with_target(make_filter("f-relation", "IS_EMPTY", "", None), "f-text"),
            &fields,
            &deps
        ),
        Some(
            json!({ "company": { "or": [{ "name": { "ilike": "" } }, { "name": { "is": "NULL" } }] } })
        )
    );
    // 'should dispatch to target type switch (SELECT target)'
    assert_eq!(
        turn(
            &with_target(
                make_filter("f-relation", "IS", "[\"ACTIVE\"]", None),
                "f-select"
            ),
            &fields,
            &deps
        ),
        Some(json!({ "company": { "status": { "in": ["ACTIVE"] } } }))
    );
    let ids = format!("[\"{}\"]", UUID1);
    // 'should keep relation filter-by-id behaviour when no target field is set'
    assert!(has_path(
        &turn(&make_filter("f-relation", "IS", &ids, None), &fields, &deps),
        "companyId.in"
    ));
    // 'should resolve a relation target field to its foreign key'
    assert_eq!(
        turn(
            &with_target(
                make_filter("f-relation", "IS", &ids, None),
                "f-relation-account-owner"
            ),
            &fields,
            &deps
        ),
        Some(json!({ "company": { "accountOwnerId": { "in": [UUID1] } } }))
    );
    // 'should resolve a relation target field set to the current workspace member'
    let me =
        json!({ "isCurrentWorkspaceMemberSelected": true, "selectedRecordIds": [] }).to_string();
    let deps_me = RecordFilterValueDependencies::from_json(
        &json!({ "timeZone": "UTC", "currentWorkspaceMemberId": UUID2 }),
    );
    assert_eq!(
        turn(
            &with_target(
                make_filter("f-relation", "IS", &me, None),
                "f-relation-account-owner"
            ),
            &fields,
            &deps_me
        ),
        Some(json!({ "company": { "accountOwnerId": { "in": [UUID2] } } }))
    );
}

#[test]
fn spec_turn_record_filter_traversed_morph_relations() {
    let morph = |t: &str, id: &str, s: &str, p: &str| json!({ "type": t, "targetObjectMetadata": { "id": id, "nameSingular": s, "namePlural": p } });
    let mut fields = fields_of(json!([
        { "id": "f-from-morph", "name": "from", "type": "MORPH_RELATION", "label": "From",
          "relation": { "sourceObjectMetadata": { "id": "o-transaction" } },
          "morphRelations": [morph("MANY_TO_ONE", "o-wallet", "wallet", "wallets"), morph("MANY_TO_ONE", "o-trading-account", "tradingAccount", "tradingAccounts")] },
        { "id": "f-from-plain", "name": "from", "type": "RELATION", "label": "From", "relation": { "sourceObjectMetadata": { "id": "o-transaction" } } },
        { "id": "f-trading-account-client", "name": "client", "type": "RELATION", "label": "Client", "relation": { "sourceObjectMetadata": { "id": "o-trading-account" } } },
    ]));
    let value = json!({ "selectedRecordIds": [], "isCurrentRecordSelected": true }).to_string();
    let filter = |id: &str| {
        with_target(
            make_filter(id, "IS", &value, None),
            "f-trading-account-client",
        )
    };
    let deps = RecordFilterValueDependencies::from_json(
        &json!({ "timeZone": "UTC", "currentRecord": { "id": UUID2, "objectMetadataNameSingular": "client" } }),
    );
    let run = |f: &RecordFilter, fields: &[FieldShared]| {
        turn_record_filter_into_record_gql_operation_filter(
            f,
            &FieldMap::new(fields),
            &deps,
            &spec_now(),
        )
    };
    // 'should scope a traversed filter through a plain relation'
    assert_eq!(
        run(&filter("f-from-plain"), &fields).unwrap(),
        Some(json!({ "from": { "clientId": { "in": [UUID2] } } }))
    );
    // 'should scope a traversed filter through the morph branch the traversal continues from'
    assert_eq!(
        run(&filter("f-from-morph"), &fields).unwrap(),
        Some(json!({ "fromTradingAccount": { "clientId": { "in": [UUID2] } } }))
    );
    // 'should throw when no morph branch targets the traversed object'
    fields.push(FieldShared::from_json(
        &json!({ "id": "f-unrelated", "name": "owner", "type": "RELATION", "label": "Owner",
        "relation": { "sourceObjectMetadata": { "id": "o-invoice" } } }),
    ));
    let error = run(&with_target(filter("f-from-morph"), "f-unrelated"), &fields).unwrap_err();
    assert!(error
        .message()
        .contains("No morph relation on field from targets the traversed object"));
}

#[test]
fn spec_compute_record_gql_operation_filter() {
    // 'should match Is UUID'
    let fields = fields_of(
        json!([{ "id": "company-id-field", "name": "id", "label": "ID", "type": "UUID" }]),
    );
    let uuid = "4f83d5c0-7c7a-4f67-9f29-0a6aad1f4eb1";
    let filters = vec![make_filter("company-id-field", "IS", uuid, None)];
    let result =
        compute_record_gql_operation_filter(&fields, &filters, &[], &spec_deps(), &spec_now())
            .unwrap();
    assert_eq!(result, json!({ "id": { "in": [uuid] } }));
}

#[test]
fn spec_turn_record_filter_groups() {
    let fields = FieldMap::new(&fields_of(json!([
        { "id": "f1", "name": "name", "type": "TEXT", "label": "Name" },
        { "id": "f2", "name": "age", "type": "NUMBER", "label": "Age" },
    ])));
    let deps = RecordFilterValueDependencies::default();
    let in_group = |g: &str| {
        RecordFilter::from_json(&json!({ "fieldMetadataId": "f1", "value": "test", "operand": "CONTAINS", "recordFilterGroupId": g })).unwrap()
    };
    let groups = |v: Value| -> Vec<RecordFilterGroup> {
        v.as_array()
            .unwrap()
            .iter()
            .map(RecordFilterGroup::from_json)
            .collect()
    };
    let run = |filters: &[RecordFilter], gs: &[RecordFilterGroup], current: &str| {
        turn_record_filter_groups_into_gql_operation_filter(
            filters,
            &fields,
            gs,
            Some(current),
            &deps,
            &spec_now(),
        )
        .unwrap()
    };
    // 'should return undefined when group is not found'
    assert_eq!(run(&[], &[], "nonexistent"), None);
    // 'should return AND filter for AND logical operator'
    assert!(has_path(
        &run(
            &[in_group("group1")],
            &groups(json!([{ "id": "group1", "logicalOperator": "AND" }])),
            "group1"
        ),
        "and"
    ));
    // 'should return OR filter for OR logical operator'
    assert!(has_path(
        &run(
            &[in_group("group1")],
            &groups(json!([{ "id": "group1", "logicalOperator": "OR" }])),
            "group1"
        ),
        "or"
    ));
    // 'should handle nested groups'
    let nested = run(
        &[in_group("subgroup1")],
        &groups(json!([
            { "id": "group1", "logicalOperator": "AND" },
            { "id": "subgroup1", "parentRecordFilterGroupId": "group1", "logicalOperator": "OR" },
        ])),
        "group1",
    );
    assert!(has_path(&nested, "and"));
    assert!(!nested.unwrap()["and"].as_array().unwrap().is_empty());
}

#[test]
fn spec_is_record_filter_value_valid() {
    use ViewFilterOperand as Op;
    let v = |s: &str| Nullish::Value(s.to_string());
    // it.each 'should return true for %s regardless of value' (6 rows)
    for op in [
        Op::IsNotNull,
        Op::IsEmpty,
        Op::IsNotEmpty,
        Op::IsInPast,
        Op::IsInFuture,
        Op::IsToday,
    ] {
        assert!(is_record_filter_value_valid(op, &v("")));
        assert!(is_record_filter_value_valid(op, &Nullish::Undefined));
        assert!(is_record_filter_value_valid(op, &v("[]")));
        assert!(is_record_filter_value_valid(op, &v("some-value")));
    }
    // four it.each tables over the 9 operands expecting a value (36 rows)
    for op in [
        Op::Is,
        Op::IsNot,
        Op::Contains,
        Op::DoesNotContain,
        Op::GreaterThanOrEqual,
        Op::LessThanOrEqual,
        Op::IsBefore,
        Op::IsAfter,
        Op::IsRelative,
    ] {
        assert!(
            is_record_filter_value_valid(op, &v("some-value")),
            "{:?} with a valid value",
            op
        );
        assert!(
            !is_record_filter_value_valid(op, &v("")),
            "{:?} with empty string",
            op
        );
        assert!(
            !is_record_filter_value_valid(op, &Nullish::Undefined),
            "{:?} with undefined",
            op
        );
        assert!(
            !is_record_filter_value_valid(op, &v("[]")),
            "{:?} with \"[]\"",
            op
        );
    }
    // edge cases
    assert!(is_record_filter_value_valid(Op::Is, &v("0")));
    assert!(is_record_filter_value_valid(Op::Is, &v("false")));
    assert!(is_record_filter_value_valid(Op::Is, &v("   ")));
    assert!(is_record_filter_value_valid(
        Op::Is,
        &v("[\"value1\",\"value2\"]")
    ));
}

fn empty_filter(sub_field_name: Option<&str>) -> RecordFilter {
    let mut f = json!({ "fieldMetadataId": "f1", "value": "", "operand": "IS_EMPTY" });
    if let Some(s) = sub_field_name {
        f["subFieldName"] = json!(s);
    }
    RecordFilter::from_json(&f).unwrap()
}

#[test]
fn spec_compute_empty_gql_operation_filter_for_emails_and_links() {
    // emails
    let r =
        compute_empty_gql_operation_filter_for_emails(&empty_filter(Some("primaryEmail")), "email")
            .unwrap();
    assert_eq!(r["or"].as_array().unwrap().len(), 2);
    let r = compute_empty_gql_operation_filter_for_emails(
        &empty_filter(Some("additionalEmails")),
        "email",
    )
    .unwrap();
    assert!(r.get("or").is_some());
    let e = compute_empty_gql_operation_filter_for_emails(&empty_filter(Some("unknown")), "email")
        .unwrap_err();
    assert!(e.message().contains("Unknown subfield name"));
    let r = compute_empty_gql_operation_filter_for_emails(&empty_filter(None), "email").unwrap();
    assert_eq!(r["and"].as_array().unwrap().len(), 2);
    // links
    for s in ["primaryLinkLabel", "primaryLinkUrl", "secondaryLinks"] {
        assert!(
            compute_empty_gql_operation_filter_for_links(&empty_filter(Some(s)), "links")
                .unwrap()
                .get("or")
                .is_some()
        );
    }
    let e = compute_empty_gql_operation_filter_for_links(&empty_filter(Some("unknown")), "links")
        .unwrap_err();
    assert!(e.message().contains("Unknown subfield name"));
    let r = compute_empty_gql_operation_filter_for_links(&empty_filter(None), "links").unwrap();
    assert_eq!(r["and"].as_array().unwrap().len(), 3);
}

#[test]
fn spec_generate_ilike_filters_for_composite_fields() {
    assert_eq!(
        json!(generate_ilike_filters_for_composite_fields(
            "john",
            "baseField",
            &["subField1", "subField2"],
            false
        )),
        json!([{ "baseField": { "subField1": { "ilike": "%john%" } } }, { "baseField": { "subField2": { "ilike": "%john%" } } }])
    );
    let both = |t: &str| json!({ "or": [{ "name": { "firstName": { "ilike": format!("%{}%", t) } } }, { "name": { "lastName": { "ilike": format!("%{}%", t) } } }] });
    let names = ["firstName", "lastName"];
    assert_eq!(
        json!(generate_ilike_filters_for_composite_fields(
            "john doe", "name", &names, false
        )),
        json!([{ "and": [both("john"), both("doe")] }])
    );
    assert_eq!(
        json!(generate_ilike_filters_for_composite_fields(
            "doe john", "name", &names, false
        )),
        json!([{ "and": [both("doe"), both("john")] }])
    );
    assert_eq!(
        generate_ilike_filters_for_composite_fields("  john   doe  ", "name", &names, false),
        generate_ilike_filters_for_composite_fields("john doe", "name", &names, false)
    );
    assert_eq!(
        json!(generate_ilike_filters_for_composite_fields(
            "  john  ", "name", &names, false
        )),
        json!([{ "name": { "firstName": { "ilike": "%john%" } } }, { "name": { "lastName": { "ilike": "%john%" } } }])
    );
    assert_eq!(
        json!(generate_ilike_filters_for_composite_fields(
            "john doe",
            "name",
            &["firstName"],
            true
        )),
        json!([{ "or": [{ "name": { "firstName": { "is": "NULL" } } }, { "name": { "firstName": { "ilike": "" } } }] }])
    );
}

fn empty_params(
    field_type: &str,
    operand: &str,
    sub_field_name: Option<&str>,
) -> Result<Value, ViewFilterError> {
    let field =
        FieldShared::from_json(&json!({ "id": "f1", "name": "testField", "type": field_type }));
    let mut f = json!({ "fieldMetadataId": "f1", "value": "", "operand": operand });
    if let Some(s) = sub_field_name {
        f["subFieldName"] = json!(s);
    }
    get_empty_record_gql_operation_filter(
        ViewFilterOperand::parse(operand).unwrap(),
        &field,
        &RecordFilter::from_json(&f).unwrap(),
    )
}

fn morph_owner_field() -> FieldShared {
    FieldShared::from_json(
        &json!({ "id": "f1", "name": "owner", "type": "MORPH_RELATION", "morphRelations": [
            { "type": "MANY_TO_ONE", "targetObjectMetadata": { "id": "company-id", "nameSingular": "company", "namePlural": "companies" } },
            { "type": "MANY_TO_ONE", "targetObjectMetadata": { "id": "person-id", "nameSingular": "person", "namePlural": "people" } },
        ]}),
    )
}

#[test]
fn spec_get_empty_record_gql_operation_filter() {
    let is_null = json!({ "testField": { "is": "NULL" } });
    let has = |r: Result<Value, ViewFilterError>, key: &str| r.unwrap().get(key).is_some();
    assert!(has(empty_params("TEXT", "IS_EMPTY", None), "or"));
    for t in ["NUMBER", "DATE", "DATE_TIME", "SELECT"] {
        assert_eq!(empty_params(t, "IS_EMPTY", None).unwrap(), is_null, "{}", t);
    }
    assert!(has(empty_params("MULTI_SELECT", "IS_EMPTY", None), "or"));
    assert_eq!(empty_params("RATING", "IS_EMPTY", None).unwrap(), is_null);
    assert_eq!(
        empty_params("RELATION", "IS_EMPTY", None).unwrap(),
        json!({ "testFieldId": { "is": "NULL" } })
    );
    let filter = empty_filter(None);
    assert_eq!(
        get_empty_record_gql_operation_filter(
            ViewFilterOperand::IsEmpty,
            &morph_owner_field(),
            &filter
        )
        .unwrap(),
        json!({ "and": [{ "ownerCompanyId": { "is": "NULL" } }, { "ownerPersonId": { "is": "NULL" } }] })
    );
    assert_eq!(
        empty_params("MORPH_RELATION", "IS_EMPTY", None).unwrap(),
        json!({ "testFieldId": { "is": "NULL" } })
    );
    assert_eq!(empty_params("UUID", "IS_EMPTY", None).unwrap(), is_null);
    assert!(has(empty_params("CURRENCY", "IS_EMPTY", None), "or"));
    assert_eq!(
        empty_params("CURRENCY", "IS_EMPTY", Some("amountMicros")).unwrap(),
        json!({ "or": [{ "testField": { "amountMicros": { "is": "NULL" } } }] })
    );
    assert_eq!(
        empty_params("CURRENCY", "IS_EMPTY", Some("currencyCode")).unwrap(),
        json!({ "or": [{ "testField": { "currencyCode": { "is": "NULL" } } }] })
    );
    for t in ["ACTOR", "ARRAY", "RAW_JSON", "FILES"] {
        assert!(has(empty_params(t, "IS_EMPTY", None), "or"), "{}", t);
    }
    assert!(has(empty_params("FULL_NAME", "IS_EMPTY", None), "and"));
    assert!(has(
        empty_params("FULL_NAME", "IS_EMPTY", Some("firstName")),
        "or"
    ));
    assert!(has(empty_params("PHONES", "IS_EMPTY", None), "and"));
    assert!(has(
        empty_params("PHONES", "IS_EMPTY", Some("primaryPhoneNumber")),
        "or"
    ));
    assert!(has(
        empty_params("PHONES", "IS_EMPTY", Some("additionalPhones")),
        "or"
    ));
    let address = empty_params("ADDRESS", "IS_EMPTY", None).unwrap();
    assert_eq!(address["and"].as_array().unwrap().len(), 6);
    assert!(has(
        empty_params("ADDRESS", "IS_EMPTY", Some("addressCity")),
        "or"
    ));
    assert!(has(empty_params("LINKS", "IS_EMPTY", None), "and"));
    assert!(has(empty_params("EMAILS", "IS_EMPTY", None), "and"));
    // IS_NOT_EMPTY operand
    assert!(has(empty_params("TEXT", "IS_NOT_EMPTY", None), "not"));
    assert_eq!(
        get_empty_record_gql_operation_filter(
            ViewFilterOperand::IsNotEmpty,
            &morph_owner_field(),
            &filter
        )
        .unwrap(),
        json!({ "not": { "and": [{ "ownerCompanyId": { "is": "NULL" } }, { "ownerPersonId": { "is": "NULL" } }] } })
    );
    assert_eq!(
        empty_params("CURRENCY", "IS_NOT_EMPTY", Some("currencyCode")).unwrap(),
        json!({ "not": { "or": [{ "testField": { "currencyCode": { "is": "NULL" } } }] } })
    );
}

// ---------------------------------------------------------------------------------------------------------------
// own tests: JS never throws on a range, Rust must not panic
// ---------------------------------------------------------------------------------------------------------------

#[test]
fn short_and_odd_inputs_do_not_panic() {
    let fields = spec_fields();
    for value in ["", "+", "-", "[", "\"", "{", "1", "T", "{{", "]", "e", "."] {
        for id in [
            "f-text",
            "f-number",
            "f-date",
            "f-datetime",
            "f-select",
            "f-multiselect",
            "f-rating",
            "f-relation",
            "f-currency",
            "f-fullname",
            "f-address",
            "f-actor",
            "f-phones",
            "f-uuid",
            "f-bool",
        ] {
            for op in ViewFilterOperand::ALL {
                for sub_field in [
                    None,
                    Some("source"),
                    Some("addressCountry"),
                    Some("currencyCode"),
                    Some("x"),
                ] {
                    let _ = turn_record_filter_into_record_gql_operation_filter(
                        &make_filter(id, op.as_str(), value, sub_field),
                        &FieldMap::new(&fields),
                        &spec_deps(),
                        &spec_now(),
                    );
                }
            }
        }
        let _ = json_parse(value);
        let _ = crate::tail_instant::Instant::from_iso(value);
        let _ = crate::tail_instant::PlainDate::from_iso(value);
    }
}

#[test]
fn json_parse_numbers_as_v8_reads_them() {
    assert_eq!(
        json_parse("[1e400]").unwrap(),
        json!([{ "$js": "Infinity" }])
    );
    assert_eq!(json_parse("-0").unwrap(), json!({ "$js": "-0" }));
    assert_eq!(
        json_parse("{\"a\":\"1e400\"}").unwrap(),
        json!({ "a": "1e400" })
    );
    assert!(json_parse("01").is_err());
    assert!(json_parse("1.").is_err());
}
