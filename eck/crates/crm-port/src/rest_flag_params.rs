//! Q-011 `rest_flag_params`: the single-parameter readers of the REST query
//! string.
//!
//! Ports, file by file (all under
//! `packages/twenty-server/src/engine/api/rest/input-request-parsers/`):
//!
//! - `soft-delete-parser-utils/parse-soft-delete-rest-request.util.ts` ->
//!   [`parse_soft_delete_rest_request`]
//! - `upsert-parser-utils/parse-upsert-rest-request.util.ts` ->
//!   [`parse_upsert_rest_request`]
//! - `view-id-parser-utils/parse-view-id-rest-request.util.ts` ->
//!   [`parse_view_id_rest_request`]
//! - `group-by-with-records/parse-include-records-sample-rest-request.util.ts`
//!   -> [`parse_include_records_sample_rest_request`]
//! - `fields-parser-utils/parse-fields-rest-request.util.ts` ->
//!   [`parse_fields_rest_request`]
//! - `aggregate-fields-parser-utils/parse-aggregate-fields-rest-request.util.ts`
//!   -> [`parse_aggregate_fields_rest_request`]
//! - `group-by-parser-utils/parse-group-by-rest-request.util.ts` ->
//!   [`parse_group_by_rest_request`]
//! - `order-by-with-group-by-parser-utils/parse-order-by-with-group-by-rest-request.util.ts`
//!   -> [`parse_order_by_with_group_by_rest_request`]
//!
//! Query values are `Option<&Value>` (`None` = parameter absent).
//! Upstream `isDefined` (`packages/twenty-shared/src/utils/validation/
//! isDefined.ts:3-5`) is `!isUndefined(value) && !isNull(value)`: a JSON
//! `null` is NOT defined. The flag readers answer `false` for it either way
//! (only the exact string `'true'` is true); `fields` returns `undefined`
//! and `aggregate` returns `{}` for it ([`crate::shared_basics::is_defined`]).

use crate::js::{js_order_own_keys, js_to_string};
use crate::port_errors::{
    PortError, RestInputRequestParserException, RestInputRequestParserExceptionCode,
    STANDARD_ERROR_MESSAGE,
};
use crate::shared_basics::is_defined;
use serde_json::{Map, Value};

/// `parseSoftDeleteRestRequest`.
pub fn parse_soft_delete_rest_request(soft_delete_query: Option<&Value>) -> bool {
    is_exact_string_true(soft_delete_query)
}

/// `parseUpsertRestRequest`.
pub fn parse_upsert_rest_request(upsert_query: Option<&Value>) -> bool {
    is_exact_string_true(upsert_query)
}

/// `parseIncludeRecordsSampleRestRequest`.
pub fn parse_include_records_sample_rest_request(
    include_records_sample_query: Option<&Value>,
) -> bool {
    is_exact_string_true(include_records_sample_query)
}

fn is_exact_string_true(value: Option<&Value>) -> bool {
    matches!(value, Some(Value::String(text)) if text == "true")
}

/// `parseViewIdRestRequest`: the value when it is a string.
pub fn parse_view_id_rest_request(view_id_query: Option<&Value>) -> Option<String> {
    match view_id_query {
        Some(Value::String(text)) => Some(text.clone()),
        _ => None,
    }
}

/// `parseFieldsRestRequest`: a comma list (string or array of strings),
/// trimmed and de-duplicated in first-occurrence order. `Ok(None)` is the
/// parameter being absent.
pub fn parse_fields_rest_request(
    fields_query: Option<&Value>,
) -> Result<Option<Vec<String>>, RestInputRequestParserException> {
    // `!isDefined(rawFields)`: absent and null both give `undefined`
    let Some(raw_fields) = fields_query.filter(|value| is_defined(Some(value))) else {
        return Ok(None);
    };

    let raw_fields_values: Vec<&Value> = match raw_fields {
        Value::Array(items) => items.iter().collect(),
        other => vec![other],
    };

    if !raw_fields_values
        .iter()
        .all(|value| matches!(value, Value::String(_)))
    {
        return Err(RestInputRequestParserException::new(
            "'fields' parameter invalid. Expected a comma-separated list of field names, e.g. fields=id,name",
            RestInputRequestParserExceptionCode::InvalidFieldsQueryParam,
        ));
    }

    // [...new Set(...)] keeps first occurrences, in order.
    let mut field_names: Vec<String> = Vec::new();
    for raw_fields_value in raw_fields_values {
        let Value::String(text) = raw_fields_value else {
            continue; // not reachable: every value was checked to be a string
        };
        for field_name in text.split(',') {
            let field_name = crate::js::js_trim(field_name);
            if !field_name.is_empty() && !field_names.iter().any(|name| name == field_name) {
                field_names.push(field_name.to_string());
            }
        }
    }

    if field_names.is_empty() {
        return Err(RestInputRequestParserException::new(
            "'fields' parameter is empty. Expected a comma-separated list of field names, e.g. fields=id,name",
            RestInputRequestParserExceptionCode::InvalidFieldsQueryParam,
        ));
    }

    Ok(Some(field_names))
}

const INVALID_AGGREGATE_MESSAGE: &str = "Invalid aggregate query parameter - should be a valid array of string - ex: [\"countNotEmptyId\", \"countEmptyField\"]";

/// `parseAggregateFieldsRestRequest`: a JSON array of names turned into
/// `{name: true}`. The `.reduce` inside upstream's try block means any
/// non-array parse result (object, number) fails with the same message as
/// unparsable JSON; non-string items become object keys through their
/// string form, as JavaScript does.
pub fn parse_aggregate_fields_rest_request(
    aggregate_query: Option<&Value>,
) -> Result<Value, RestInputRequestParserException> {
    // `!isDefined(aggregateFieldsQuery)`: absent and null both give `{}`
    let Some(aggregate_fields_query) = aggregate_query.filter(|value| is_defined(Some(value)))
    else {
        return Ok(Value::Object(Map::new()));
    };

    let Value::String(aggregate_fields_query) = aggregate_fields_query else {
        return Err(RestInputRequestParserException::with_user_friendly_message(
            INVALID_AGGREGATE_MESSAGE,
            RestInputRequestParserExceptionCode::InvalidAggregateFieldsQueryParam,
            STANDARD_ERROR_MESSAGE,
        ));
    };

    let parsed: Value = serde_json::from_str(aggregate_fields_query).map_err(|_| {
        RestInputRequestParserException::with_user_friendly_message(
            INVALID_AGGREGATE_MESSAGE,
            RestInputRequestParserExceptionCode::InvalidAggregateFieldsQueryParam,
            STANDARD_ERROR_MESSAGE,
        )
    })?;

    let Value::Array(aggregate_fields) = parsed else {
        // `reduce` on a non-array throws inside upstream's try block.
        return Err(RestInputRequestParserException::with_user_friendly_message(
            INVALID_AGGREGATE_MESSAGE,
            RestInputRequestParserExceptionCode::InvalidAggregateFieldsQueryParam,
            STANDARD_ERROR_MESSAGE,
        ));
    };

    // `acc[field] = true`: the key is the string form of the item; assigning
    // to `__proto__` sets the prototype slot (ignored for `true`) and creates
    // no key; integer-like keys come first in JS own-key order.
    let mut entries: Vec<(String, Value)> = Vec::new();
    for field in aggregate_fields {
        let key = js_to_string(&field);
        if key != "__proto__" && !entries.iter().any(|(existing, _)| *existing == key) {
            entries.push((key, Value::Bool(true)));
        }
    }

    Ok(Value::Object(js_order_own_keys(entries)))
}

const INVALID_GROUP_BY_MESSAGE: &str = "Invalid group_by query parameter - should be a valid array of objects - ex: [{\"firstField\": true}, {\"secondField\": {\"subField\": true}}, {\"dateField\": {\"granularity\": 'DAY'}}]";

/// `parseGroupByRestRequest`: `JSON.parse` of the parameter, returned as
/// parsed (upstream does not re-validate the shape here). Absent or
/// non-string, or unparsable JSON, is the same error.
pub fn parse_group_by_rest_request(
    group_by_query: Option<&Value>,
) -> Result<Value, RestInputRequestParserException> {
    let Some(group_by_query) = group_by_query else {
        return Err(RestInputRequestParserException::new(
            INVALID_GROUP_BY_MESSAGE,
            RestInputRequestParserExceptionCode::InvalidGroupByQueryParam,
        ));
    };

    let Value::String(group_by_query) = group_by_query else {
        return Err(RestInputRequestParserException::new(
            INVALID_GROUP_BY_MESSAGE,
            RestInputRequestParserExceptionCode::InvalidGroupByQueryParam,
        ));
    };

    serde_json::from_str(group_by_query).map_err(|_| {
        RestInputRequestParserException::new(
            INVALID_GROUP_BY_MESSAGE,
            RestInputRequestParserExceptionCode::InvalidGroupByQueryParam,
        )
    })
}

const INVALID_ORDER_BY_WITH_GROUP_BY_MESSAGE: &str = "Invalid order_by query parameter - should be a valid array of objects - ex: [{\"firstField\": \"AscNullsFirst\"}, {\"secondField\": {\"subField\": \"DescNullsLast\"}}, {\"aggregate\": {\"aggregateField\": \"DescNullsLast\"}}, {dateField: {\"orderBy\": \"AscNullsFirst\", \"granularity\": \"DAY\"}}]";

/// `parseOrderByWithGroupByRestRequest`: absent or non-string is
/// `Ok(None)`; unparsable JSON is a NestJS `BadRequestException` whose
/// second upstream argument (the exception code string) is only its
/// DESCRIPTION — it is not part of the message and is not carried here.
pub fn parse_order_by_with_group_by_rest_request(
    order_by_query: Option<&Value>,
) -> Result<Option<Value>, PortError> {
    let Some(order_by_with_group_by_query) = order_by_query else {
        return Ok(None);
    };

    let Value::String(order_by_with_group_by_query) = order_by_with_group_by_query else {
        return Ok(None);
    };

    serde_json::from_str(order_by_with_group_by_query)
        .map(Some)
        .map_err(|_| PortError::BadRequest(INVALID_ORDER_BY_WITH_GROUP_BY_MESSAGE.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    // parse-soft-delete: all 5 cases (parse-upsert and
    // parse-include-records-sample share the shape).
    #[test]
    fn spec_soft_delete() {
        assert!(!parse_soft_delete_rest_request(None));
        assert!(parse_soft_delete_rest_request(Some(&json!("true"))));
        assert!(!parse_soft_delete_rest_request(Some(&json!("false"))));
        assert!(!parse_soft_delete_rest_request(Some(&json!(""))));
        assert!(!parse_soft_delete_rest_request(Some(&json!(true))));
    }

    #[test]
    fn spec_upsert() {
        assert!(!parse_upsert_rest_request(None));
        assert!(parse_upsert_rest_request(Some(&json!("true"))));
        assert!(!parse_upsert_rest_request(Some(&json!("false"))));
        assert!(!parse_upsert_rest_request(Some(&json!(""))));
        assert!(!parse_upsert_rest_request(Some(&json!(true))));
    }

    #[test]
    fn include_records_sample_matches_the_same_shape() {
        assert!(!parse_include_records_sample_rest_request(None));
        assert!(parse_include_records_sample_rest_request(Some(&json!(
            "true"
        ))));
        assert!(!parse_include_records_sample_rest_request(Some(&json!(
            true
        ))));
        assert!(!parse_include_records_sample_rest_request(Some(
            &Value::Null
        )));
    }

    // parse-view-id: both cases.
    #[test]
    fn spec_view_id() {
        assert_eq!(parse_view_id_rest_request(None), None);
        assert_eq!(
            parse_view_id_rest_request(Some(&json!("20202020-e29b-41d4-a716-446655440000"))),
            Some("20202020-e29b-41d4-a716-446655440000".to_string())
        );
        // A non-string value is undefined.
        assert_eq!(parse_view_id_rest_request(Some(&json!(5))), None);
    }

    // parse-fields: all 5 cases.
    #[test]
    fn spec_fields_undefined_when_absent() {
        assert_eq!(parse_fields_rest_request(None).unwrap(), None);
    }

    #[test]
    fn spec_fields_trims_ignores_empties_and_dedupes() {
        assert_eq!(
            parse_fields_rest_request(Some(&json!(" name , emails , name ,, "))).unwrap(),
            Some(vec!["name".to_string(), "emails".to_string()])
        );
    }

    #[test]
    fn spec_fields_merges_repeated_parameters() {
        assert_eq!(
            parse_fields_rest_request(Some(&json!(["name", "emails,company"]))).unwrap(),
            Some(vec![
                "name".to_string(),
                "emails".to_string(),
                "company".to_string()
            ])
        );
    }

    #[test]
    fn spec_fields_throws_when_empty() {
        let error = parse_fields_rest_request(Some(&json!(""))).unwrap_err();
        assert_eq!(
            error.code(),
            &RestInputRequestParserExceptionCode::InvalidFieldsQueryParam
        );
        assert_eq!(
            parse_fields_rest_request(Some(&json!(" , "))).unwrap_err().message(),
            "'fields' parameter is empty. Expected a comma-separated list of field names, e.g. fields=id,name"
        );
    }

    #[test]
    fn spec_fields_throws_for_non_strings() {
        assert_eq!(
            parse_fields_rest_request(Some(&json!({"name": "true"}))).unwrap_err().message(),
            "'fields' parameter invalid. Expected a comma-separated list of field names, e.g. fields=id,name"
        );
        assert!(parse_fields_rest_request(Some(&json!(["a", 5]))).is_err());
    }

    // parse-aggregate-fields: all 6 cases.
    #[test]
    fn spec_aggregate_single_field() {
        assert_eq!(
            parse_aggregate_fields_rest_request(Some(&json!(r#"["countNotEmptyId"]"#))).unwrap(),
            json!({"countNotEmptyId": true})
        );
    }

    #[test]
    fn spec_aggregate_multiple_fields() {
        assert_eq!(
            parse_aggregate_fields_rest_request(Some(&json!(
                r#"["countNotEmptyId", "countEmptyId"]"#
            )))
            .unwrap(),
            json!({"countNotEmptyId": true, "countEmptyId": true})
        );
    }

    #[test]
    fn spec_aggregate_empty_array() {
        assert_eq!(
            parse_aggregate_fields_rest_request(Some(&json!("[]"))).unwrap(),
            json!({})
        );
    }

    #[test]
    fn spec_aggregate_throws_for_non_string_parameter() {
        let error =
            parse_aggregate_fields_rest_request(Some(&json!(["countNotEmptyId"]))).unwrap_err();
        assert_eq!(
            error.code(),
            &RestInputRequestParserExceptionCode::InvalidAggregateFieldsQueryParam
        );
        assert_eq!(error.message(), INVALID_AGGREGATE_MESSAGE);
        assert_eq!(error.user_friendly_message(), STANDARD_ERROR_MESSAGE);
    }

    #[test]
    fn spec_aggregate_throws_for_invalid_json() {
        let error =
            parse_aggregate_fields_rest_request(Some(&json!("not-valid-json"))).unwrap_err();
        assert_eq!(error.message(), INVALID_AGGREGATE_MESSAGE);
        // A valid-JSON non-array also lands in the same message (the reduce
        // throws inside the try block).
        let error = parse_aggregate_fields_rest_request(Some(&json!("42"))).unwrap_err();
        assert_eq!(error.message(), INVALID_AGGREGATE_MESSAGE);
        let error = parse_aggregate_fields_rest_request(Some(&json!(r#"{"a":1}"#))).unwrap_err();
        assert_eq!(error.message(), INVALID_AGGREGATE_MESSAGE);
    }

    #[test]
    fn spec_aggregate_undefined_gives_empty_object() {
        assert_eq!(
            parse_aggregate_fields_rest_request(None).unwrap(),
            json!({})
        );
    }

    // parse-group-by: all 5 cases.
    #[test]
    fn spec_group_by_parses_mixed_field_types() {
        assert_eq!(
            parse_group_by_rest_request(Some(&json!(
                r#"[{"firstField": true}, {"fieldCurrency": {"amountMicros": true}}, {"createdAt": {"granularity": "WEEK"}}]"#
            )))
            .unwrap(),
            json!([
                {"firstField": true},
                {"fieldCurrency": {"amountMicros": true}},
                {"createdAt": {"granularity": "WEEK"}}
            ])
        );
    }

    #[test]
    fn spec_group_by_parses_empty_array() {
        assert_eq!(
            parse_group_by_rest_request(Some(&json!("[]"))).unwrap(),
            json!([])
        );
    }

    #[test]
    fn spec_group_by_throws_for_non_string_parameter() {
        let error = parse_group_by_rest_request(Some(&json!([{"firstField": true}]))).unwrap_err();
        assert_eq!(
            error.code(),
            &RestInputRequestParserExceptionCode::InvalidGroupByQueryParam
        );
        assert_eq!(error.message(), INVALID_GROUP_BY_MESSAGE);
    }

    #[test]
    fn spec_group_by_throws_for_invalid_json() {
        let error = parse_group_by_rest_request(Some(&json!("not-valid-json"))).unwrap_err();
        assert_eq!(error.message(), INVALID_GROUP_BY_MESSAGE);
    }

    #[test]
    fn spec_group_by_throws_when_undefined() {
        let error = parse_group_by_rest_request(None).unwrap_err();
        assert_eq!(error.message(), INVALID_GROUP_BY_MESSAGE);
    }

    // parse-order-by-with-group-by: all 4 cases.
    #[test]
    fn spec_order_by_with_group_by_parses_mixed_types() {
        assert_eq!(
            parse_order_by_with_group_by_rest_request(Some(&json!(
                r#"[{"field_1": "AscNullsFirst"}, {"fieldCurrency": {"amountMicros": "DescNullsLast"}}, {"aggregate": {"countNotEmptyId": "AscNullsFirst"}}, {"createdAt": {"orderBy": "DescNullsLast", "granularity": "WEEK"}}]"#
            )))
            .unwrap()
            .unwrap(),
            json!([
                {"field_1": "AscNullsFirst"},
                {"fieldCurrency": {"amountMicros": "DescNullsLast"}},
                {"aggregate": {"countNotEmptyId": "AscNullsFirst"}},
                {"createdAt": {"orderBy": "DescNullsLast", "granularity": "WEEK"}}
            ])
        );
    }

    #[test]
    fn spec_order_by_with_group_by_parses_empty_array() {
        assert_eq!(
            parse_order_by_with_group_by_rest_request(Some(&json!("[]"))).unwrap(),
            Some(json!([]))
        );
    }

    #[test]
    fn spec_order_by_with_group_by_undefined_gives_none() {
        assert_eq!(
            parse_order_by_with_group_by_rest_request(None).unwrap(),
            None
        );
        // A non-string value is also undefined.
        assert_eq!(
            parse_order_by_with_group_by_rest_request(Some(&json!(5))).unwrap(),
            None
        );
    }

    #[test]
    fn spec_order_by_with_group_by_throws_for_invalid_json() {
        let error =
            parse_order_by_with_group_by_rest_request(Some(&json!("not-valid-json"))).unwrap_err();
        assert_eq!(error.message(), INVALID_ORDER_BY_WITH_GROUP_BY_MESSAGE);
    }

    // ---- null is not defined (isDefined.ts:3-5)

    #[test]
    fn fields_and_aggregate_treat_null_as_undefined() {
        assert_eq!(parse_fields_rest_request(Some(&Value::Null)).unwrap(), None);
        assert_eq!(
            parse_aggregate_fields_rest_request(Some(&Value::Null)).unwrap(),
            json!({})
        );
        // and the flag readers answer false for null, as for undefined
        assert!(!parse_soft_delete_rest_request(Some(&Value::Null)));
        assert!(!parse_upsert_rest_request(Some(&Value::Null)));
        assert_eq!(parse_view_id_rest_request(Some(&Value::Null)), None);
    }

    #[test]
    fn aggregate_keys_follow_js_own_key_order_and_skip_proto() {
        // `acc[field] = true`: integer-like keys first, `__proto__` creates no key
        let result =
            parse_aggregate_fields_rest_request(Some(&json!(r#"["b", 7, "a", 2, "__proto__"]"#)))
                .unwrap();
        let keys: Vec<&String> = result.as_object().unwrap().keys().collect();
        assert_eq!(keys, ["2", "7", "b", "a"]);
    }

    // ---- golden replay (eck/contract/js-golden/rest-flag-params.json)

    #[test]
    fn golden_rest_flag_params() {
        use crate::golden::{self, clean, query_param, undefined, Outcome};

        let golden = golden::load(include_str!(
            "../../../contract/js-golden/rest-flag-params.json"
        ));
        let thrown_rirpe = |error: &RestInputRequestParserException| Outcome::Throws {
            message: error.message().to_string(),
            code: Some(error.code().as_str().to_string()),
            user_friendly_message: Some(error.user_friendly_message().to_string()),
        };
        let stats = golden::replay("rest-flag-params", &golden, |row| {
            let function = row.function.as_deref().unwrap_or_default();
            if function == "isDefined" {
                // the rule of isDefined.ts:3-5 on a value (NaN / Infinity / -0
                // cannot be held by a `Value`: the optional rows)
                return match clean(&row.input) {
                    Ok(value) => Outcome::Output(json!(is_defined(value.as_ref()))),
                    Err(why) => Outcome::Unsupported(why),
                };
            }
            let key = match function {
                "parseSoftDeleteRestRequest" => "soft_delete",
                "parseUpsertRestRequest" => "upsert",
                "parseIncludeRecordsSampleRestRequest" => "include_records_sample",
                "parseViewIdRestRequest" => "viewId",
                "parseFieldsRestRequest" => "fields",
                "parseAggregateFieldsRestRequest" => "aggregate",
                "parseGroupByRestRequest" => "group_by",
                "parseOrderByWithGroupByRestRequest" => "order_by",
                other => return Outcome::Unsupported(format!("function {other:?}")),
            };
            let query = match query_param(&row.input, key) {
                Ok(query) => query,
                Err(why) => return Outcome::Unsupported(why),
            };
            let query = query.as_ref();
            let string_or_undefined =
                |value: Option<String>| value.map(Value::String).unwrap_or_else(undefined);
            match function {
                "parseSoftDeleteRestRequest" => {
                    Outcome::Output(json!(parse_soft_delete_rest_request(query)))
                }
                "parseUpsertRestRequest" => {
                    Outcome::Output(json!(parse_upsert_rest_request(query)))
                }
                "parseIncludeRecordsSampleRestRequest" => {
                    Outcome::Output(json!(parse_include_records_sample_rest_request(query)))
                }
                "parseViewIdRestRequest" => {
                    Outcome::Output(string_or_undefined(parse_view_id_rest_request(query)))
                }
                "parseFieldsRestRequest" => match parse_fields_rest_request(query) {
                    Ok(Some(names)) => Outcome::Output(json!({"$js": "Set", "values": names})),
                    Ok(None) => Outcome::Output(undefined()),
                    Err(error) => thrown_rirpe(&error),
                },
                "parseAggregateFieldsRestRequest" => {
                    match parse_aggregate_fields_rest_request(query) {
                        Ok(value) => Outcome::Output(value),
                        Err(error) => thrown_rirpe(&error),
                    }
                }
                "parseGroupByRestRequest" => match parse_group_by_rest_request(query) {
                    Ok(value) => Outcome::Output(value),
                    Err(error) => thrown_rirpe(&error),
                },
                _ => match parse_order_by_with_group_by_rest_request(query) {
                    Ok(Some(value)) => Outcome::Output(value),
                    Ok(None) => Outcome::Output(undefined()),
                    Err(error) => Outcome::Throws {
                        message: error.message().to_string(),
                        code: error.code().map(String::from),
                        user_friendly_message: error.user_friendly_message().map(String::from),
                    },
                },
            }
        });
        assert_eq!(stats.replayed, 300);
        // The 11 optional rows: 9 differ because `serde_json` is not
        // `JSON.parse` (3 aggregate / group_by / order_by rows each for `1e999`,
        // nesting over 128 and a lone surrogate escape: the classes declared
        // in the header of js.rs, counted here, not hidden) and 2 cannot be
        // given to the port at all (an `undefined` inside an array, a NaN
        // isDefined input).
        assert_eq!(stats.optional_mismatched, 9);
        assert_eq!(stats.optional_skipped, 2);
    }
}
