//! Q-010 `rest_pagination_params`: `limit`, `depth`, `starting_after` and
//! `ending_before` query parameters.
//!
//! Ports, file by file (all under
//! `packages/twenty-server/src/engine/api/rest/input-request-parsers/`):
//!
//! - `limit-parser-utils/parse-limit-rest-request.util.ts` ->
//!   [`parse_limit_rest_request`]
//! - `depth-parser-utils/parse-depth-rest-request.util.ts` ->
//!   [`parse_depth_rest_request`]
//! - `starting-after-parser-utils/parse-starting-after-rest-request.util.ts`
//!   -> [`parse_starting_after_rest_request`]
//! - `ending-before-parser-utils/parse-ending-before-rest-request.util.ts`
//!   -> [`parse_ending_before_rest_request`]
//!
//! The query value is `Option<&Value>` (`None` = parameter absent). Both
//! limit and depth branch on JS truthiness first (`''`, `0` and null are
//! falsy and take the default; `'0'` is truthy) and then coerce with
//! `Number()` semantics — see [`crate::js`].

use crate::js::{js_number, js_to_string, js_truthy};
use crate::port_errors::{
    RestInputRequestParserException, RestInputRequestParserExceptionCode, STANDARD_ERROR_MESSAGE,
};
use crate::query_constants::{QUERY_DEFAULT_LIMIT_RECORDS, QUERY_MAX_RECORDS};
use serde_json::Value;

/// `parseLimitRestRequest` with the upstream defaults (60 and 200).
pub fn parse_limit_rest_request(
    limit_query: Option<&Value>,
) -> Result<f64, RestInputRequestParserException> {
    parse_limit_rest_request_with_limits(
        limit_query,
        QUERY_DEFAULT_LIMIT_RECORDS,
        QUERY_MAX_RECORDS,
    )
}

/// `parseLimitRestRequest(request, defaultLimit, maxLimit)`.
pub fn parse_limit_rest_request_with_limits(
    limit_query: Option<&Value>,
    default_limit: f64,
    max_limit: f64,
) -> Result<f64, RestInputRequestParserException> {
    let Some(limit_query) = limit_query.filter(|query| js_truthy(Some(query))) else {
        return Ok(default_limit);
    };
    let limit = js_number(limit_query);

    // `!Number.isInteger(limit) || limit < 0`
    if !limit.is_finite() || limit.fract() != 0.0 || limit < 0.0 {
        return Err(RestInputRequestParserException::new(
            format!(
                "limit '{}' is invalid. Should be an integer",
                js_to_string(limit_query)
            ),
            RestInputRequestParserExceptionCode::InvalidLimitQueryParam,
        ));
    }

    Ok(limit.min(max_limit))
}

/// `parseDepthRestRequest`: 0 or 1, default 0. The error's user-friendly
/// message is `STANDARD_ERROR_MESSAGE`, overriding the code default.
///
/// Returns `depth` itself as a JS number: `0`, `1`, or `-0` for the query
/// value `'-0'` (`+'-0'` is `-0` and `[0, 1].includes(-0)` is true, so JS
/// returns it; rest-pagination-params.json row 273).
pub fn parse_depth_rest_request(
    depth_query: Option<&Value>,
) -> Result<f64, RestInputRequestParserException> {
    let Some(depth_query) = depth_query.filter(|query| js_truthy(Some(query))) else {
        return Ok(0.0);
    };
    let depth = js_number(depth_query);

    // ALLOWED_DEPTH_VALUES.includes(depth): 0 or 1 (1.0 counts as 1).
    if !(depth == 0.0 || depth == 1.0) {
        return Err(RestInputRequestParserException::with_user_friendly_message(
            format!(
                "'depth={}' parameter invalid. Allowed values are 0, 1",
                js_to_string(depth_query)
            ),
            RestInputRequestParserExceptionCode::InvalidDepthQueryParam,
            STANDARD_ERROR_MESSAGE,
        ));
    }

    Ok(depth)
}

/// `parseStartingAfterRestRequest`: the value when it is a string.
pub fn parse_starting_after_rest_request(cursor_query: Option<&Value>) -> Option<String> {
    match cursor_query {
        Some(Value::String(text)) => Some(text.clone()),
        _ => None,
    }
}

/// `parseEndingBeforeRestRequest`: the value when it is a string.
pub fn parse_ending_before_rest_request(cursor_query: Option<&Value>) -> Option<String> {
    match cursor_query {
        Some(Value::String(text)) => Some(text.clone()),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    // parse-limit-rest-request.util.spec.ts: all 5 cases.
    #[test]
    fn spec_limit_defaults_when_missing() {
        assert_eq!(parse_limit_rest_request(None).unwrap(), 60.0);
    }

    #[test]
    fn spec_limit_parses_a_string_number() {
        assert_eq!(parse_limit_rest_request(Some(&json!("10"))).unwrap(), 10.0);
    }

    #[test]
    fn spec_limit_supports_caller_specific_defaults_and_maximums() {
        assert_eq!(
            parse_limit_rest_request_with_limits(None, 1000.0, 1000.0).unwrap(),
            1000.0
        );
        assert_eq!(
            parse_limit_rest_request_with_limits(Some(&json!("1500")), 1000.0, 1000.0).unwrap(),
            1000.0
        );
    }

    #[test]
    fn spec_limit_throws_for_non_numbers() {
        assert_eq!(
            parse_limit_rest_request(Some(&json!("aaa")))
                .unwrap_err()
                .message(),
            "limit 'aaa' is invalid. Should be an integer"
        );
    }

    #[test]
    fn spec_limit_throws_for_negative() {
        assert_eq!(
            parse_limit_rest_request(Some(&json!(-1)))
                .unwrap_err()
                .message(),
            "limit '-1' is invalid. Should be an integer"
        );
    }

    // parse-depth-rest-request.util.spec.ts: all 4 cases.
    #[test]
    fn spec_depth_defaults_to_0() {
        assert_eq!(parse_depth_rest_request(None).unwrap(), 0.0);
    }

    #[test]
    fn spec_depth_parses_zero() {
        assert_eq!(parse_depth_rest_request(Some(&json!("0"))).unwrap(), 0.0);
    }

    #[test]
    fn spec_depth_throws_for_non_numbers() {
        let error = parse_depth_rest_request(Some(&json!("invalid"))).unwrap_err();
        assert_eq!(
            error.message(),
            "'depth=invalid' parameter invalid. Allowed values are 0, 1"
        );
    }

    #[test]
    fn spec_depth_throws_for_2() {
        let error = parse_depth_rest_request(Some(&json!("2"))).unwrap_err();
        assert_eq!(
            error.message(),
            "'depth=2' parameter invalid. Allowed values are 0, 1"
        );
        // The depth error overrides the friendly text with
        // STANDARD_ERROR_MESSAGE.
        assert_eq!(error.user_friendly_message(), STANDARD_ERROR_MESSAGE);
        assert_eq!(
            error.code(),
            &RestInputRequestParserExceptionCode::InvalidDepthQueryParam
        );
    }

    // The two cursor specs: 2 cases each.
    #[test]
    fn spec_starting_after() {
        assert_eq!(parse_starting_after_rest_request(None), None);
        assert_eq!(
            parse_starting_after_rest_request(Some(&json!("uuid"))),
            Some("uuid".to_string())
        );
        // A non-string value is undefined, even a number.
        assert_eq!(parse_starting_after_rest_request(Some(&json!(5))), None);
    }

    #[test]
    fn spec_ending_before() {
        assert_eq!(parse_ending_before_rest_request(None), None);
        assert_eq!(
            parse_ending_before_rest_request(Some(&json!("uuid"))),
            Some("uuid".to_string())
        );
        assert_eq!(parse_ending_before_rest_request(Some(&json!(5))), None);
    }

    // Own: the truthiness gate and Number() coercion the queue highlights.
    #[test]
    fn limit_truthiness_gate_and_number_coercion() {
        // Falsy values take the default: '', 0, null.
        assert_eq!(parse_limit_rest_request(Some(&json!(""))).unwrap(), 60.0);
        assert_eq!(parse_limit_rest_request(Some(&json!(0))).unwrap(), 60.0);
        assert_eq!(parse_limit_rest_request(Some(&Value::Null)).unwrap(), 60.0);
        // '0' is a truthy string and yields a 0 limit.
        assert_eq!(parse_limit_rest_request(Some(&json!("0"))).unwrap(), 0.0);
        // Full-string coercion: fractions, hex, exponent, whitespace.
        assert!(parse_limit_rest_request(Some(&json!("2.5"))).is_err());
        assert_eq!(
            parse_limit_rest_request(Some(&json!("0x10"))).unwrap(),
            16.0
        );
        assert_eq!(
            parse_limit_rest_request(Some(&json!("1e2"))).unwrap(),
            100.0
        );
        assert_eq!(parse_limit_rest_request(Some(&json!(" 5 "))).unwrap(), 5.0);
        // Arrays and objects coerce like JavaScript: [] is 0, junk is NaN.
        assert_eq!(parse_limit_rest_request(Some(&json!([]))).unwrap(), 0.0);
        assert!(parse_limit_rest_request(Some(&json!([1, 2]))).is_err());
        assert!(parse_limit_rest_request(Some(&json!({}))).is_err());
    }

    #[test]
    fn depth_accepts_one_and_numeric_forms() {
        assert_eq!(parse_depth_rest_request(Some(&json!("1"))).unwrap(), 1.0);
        assert_eq!(parse_depth_rest_request(Some(&json!(1))).unwrap(), 1.0);
    }

    // ---- golden replay (eck/contract/js-golden/rest-pagination-params.json)

    #[test]
    fn golden_rest_pagination_params() {
        use crate::golden::{self, num, query_param, undefined, Outcome};

        let golden = golden::load(include_str!(
            "../../../contract/js-golden/rest-pagination-params.json"
        ));
        let thrown = |error: &RestInputRequestParserException| Outcome::Throws {
            message: error.message().to_string(),
            code: Some(error.code().as_str().to_string()),
            user_friendly_message: Some(error.user_friendly_message().to_string()),
        };
        let stats = golden::replay("rest-pagination-params", &golden, |row| {
            // limit rows with caller limits carry {request, defaultLimit, maxLimit}
            let request = row.input.get("request").unwrap_or(&row.input);
            let key = match row.function.as_deref() {
                Some("parseLimitRestRequest") => "limit",
                Some("parseDepthRestRequest") => "depth",
                Some("parseStartingAfterRestRequest") => "starting_after",
                Some("parseEndingBeforeRestRequest") => "ending_before",
                other => return Outcome::Unsupported(format!("function {other:?}")),
            };
            // NaN / Infinity / -0 cannot be held by a `Value` (the optional rows)
            let query = match query_param(request, key) {
                Ok(query) => query,
                Err(why) => return Outcome::Unsupported(why),
            };
            let query = query.as_ref();
            match row.function.as_deref() {
                Some("parseLimitRestRequest") => {
                    let default_limit = row.input.get("defaultLimit").and_then(|v| v.as_f64());
                    let max_limit = row.input.get("maxLimit").and_then(|v| v.as_f64());
                    let result = match (default_limit, max_limit) {
                        (Some(default_limit), Some(max_limit)) => {
                            parse_limit_rest_request_with_limits(query, default_limit, max_limit)
                        }
                        _ => parse_limit_rest_request(query),
                    };
                    match result {
                        Ok(limit) => Outcome::Output(num(limit)),
                        Err(error) => thrown(&error),
                    }
                }
                Some("parseDepthRestRequest") => match parse_depth_rest_request(query) {
                    Ok(depth) => Outcome::Output(num(depth)),
                    Err(error) => thrown(&error),
                },
                Some("parseStartingAfterRestRequest") => Outcome::Output(
                    parse_starting_after_rest_request(query)
                        .map(Value::String)
                        .unwrap_or_else(undefined),
                ),
                _ => Outcome::Output(
                    parse_ending_before_rest_request(query)
                        .map(Value::String)
                        .unwrap_or_else(undefined),
                ),
            }
        });
        assert_eq!(stats.replayed, 298);
        // the 20 optional rows hold NaN / Infinity / -0 query values
        assert_eq!(stats.optional_skipped, 20);
        assert_eq!(stats.optional_mismatched, 0);
    }
}
