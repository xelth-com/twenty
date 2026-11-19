//! Q-007 `rest_filter_parser`: `parse_filter` turns the REST `filter`
//! string into nested JSON.
//!
//! Ports, file by file (all under
//! `packages/twenty-server/src/engine/api/rest/input-request-parsers/filter-parser-utils/`):
//!
//! - `parse-base-filter.util.ts` -> [`FilterComparators`-table],
//!   [`BaseFilter`], [`parse_base_filter`]
//! - `format-field-values.util.ts` -> [`FieldValue`],
//!   [`format_field_value`]
//! - `parse-filter.util.ts` -> [`parse_filter`]
//! - `parse-filter-rest-request.util.ts` ->
//!   [`parse_filter_rest_request`]
//!
//! Upstream's `FieldValue` (`api/rest/core/types/field-value.type.ts`, not
//! opened) is `string | number | boolean | FieldValue[]`; it is modelled
//! here as an enum because `serde_json::Value` cannot hold the `NaN` that
//! `parseFloat('a')` produces — [`FieldValue::to_json`] maps a non-finite
//! number to null for the JSON world.

use crate::js::{js_parse_float, js_parse_int, js_substring};
use crate::port_errors::{
    PortError, RestInputRequestParserException, RestInputRequestParserExceptionCode,
};
use crate::rest_filter_tokenizer::{
    add_default_conjunction_if_missing, check_filter_query, parse_filter_content,
    root_filter_conjunction_regex, split_filter_array_items,
};
use crm_core::metadata::FieldType;
use serde_json::Value;
use std::sync::OnceLock;

/// `FilterComparators`, in enum declaration order (the error message prints
/// them in this order).
pub const FILTER_COMPARATORS: &[&str] = &[
    "eq",
    "neq",
    "in",
    "containsAny",
    "is",
    "gt",
    "gte",
    "lt",
    "lte",
    "startsWith",
    "endsWith",
    "like",
    "ilike",
];

/// `Object.keys(FilterComparators).includes(comparator)`.
pub fn is_filter_comparator(comparator: &str) -> bool {
    FILTER_COMPARATORS.contains(&comparator)
}

/// The result of `parseBaseFilter`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BaseFilter {
    pub fields: Vec<String>,
    pub comparator: String,
    pub value: String,
}

/// `parseBaseFilter`: splits `field.sub[comparator]:value` with the same
/// character state machine as upstream. Errors are NestJS
/// `BadRequestException`s (message only).
///
/// The validity regex of parse-base-filter.util.ts:26,
/// `^(.+)\[(.+)\]:(.+)$`, has JS `.` (no line terminator: LF, CR, U+2028,
/// U+2029); the Rust form is
/// `^([^\n\r\u{2028}\u{2029}]+)\[([^\n\r\u{2028}\u{2029}]+)\]:([^\n\r\u{2028}\u{2029}]+)$`.
pub fn parse_base_filter(base_filter: &str) -> Result<BaseFilter, PortError> {
    static BASE_FILTER_REGEX: OnceLock<regex::Regex> = OnceLock::new();
    let base_filter_regex = BASE_FILTER_REGEX.get_or_init(|| {
        regex::Regex::new(
            r"^([^\n\r\u{2028}\u{2029}]+)\[([^\n\r\u{2028}\u{2029}]+)\]:([^\n\r\u{2028}\u{2029}]+)$",
        )
        .expect("valid regex")
    });
    if !base_filter_regex.is_match(base_filter) {
        return Err(PortError::BadRequest(format!(
            "'filter' invalid for '{base_filter}'. eg: price[gte]:10"
        )));
    }

    let mut fields = String::new();
    let mut comparator = String::new();
    let mut value = String::new();
    let mut fill_fields = true;
    let mut fill_comparator = false;
    let mut fill_value = false;

    for c in base_filter.chars() {
        if fill_value {
            value.push(c);
        }

        if c == ']' && !fill_value {
            fill_comparator = false;
        }
        if c == ':' && !fill_comparator {
            fill_value = true;
        }

        if fill_comparator {
            comparator.push(c);
        }

        if c == '[' && fill_fields {
            fill_fields = false;
            fill_comparator = true;
        }

        if fill_fields {
            fields.push(c);
        }
    }

    if !is_filter_comparator(&comparator) {
        return Err(PortError::BadRequest(format!(
            "'filter' invalid for '{base_filter}', comparator {comparator} not in {}",
            FILTER_COMPARATORS.join(", ")
        )));
    }

    Ok(BaseFilter {
        fields: fields.split('.').map(str::to_string).collect(),
        comparator,
        value,
    })
}

/// Upstream's `FieldValue`: the leaf of a parsed filter. `Object` is built
/// only by [`parse_filter`] for the nested record shape.
#[derive(Debug, Clone)]
pub enum FieldValue {
    Text(String),
    /// `parseInt`/`parseFloat` result; may be NaN, which JSON cannot carry.
    Number(f64),
    Bool(bool),
    Array(Vec<FieldValue>),
    /// An ordered object (`Record<string, FieldValue>` upstream): its keys
    /// in insertion order. Every object `parseFilter` builds has a single
    /// key.
    Object(Vec<(String, FieldValue)>),
}

impl FieldValue {
    /// The JSON view of this value. A non-finite number becomes null
    /// (upstream's `NaN` serialises to null in JSON too).
    pub fn to_json(&self) -> Value {
        match self {
            FieldValue::Text(text) => Value::String(text.clone()),
            FieldValue::Number(number) => {
                // A JS integer prints without a fraction; canonicalise so
                // the JSON view equals `json!(1)` for `Number(1.0)`.
                if number.fract() == 0.0
                    && number.is_finite()
                    && *number >= i64::MIN as f64
                    && *number <= i64::MAX as f64
                {
                    Value::from(*number as i64)
                } else {
                    serde_json::Number::from_f64(*number)
                        .map(Value::Number)
                        .unwrap_or(Value::Null)
                }
            }
            FieldValue::Bool(boolean) => Value::Bool(*boolean),
            FieldValue::Array(items) => {
                Value::Array(items.iter().map(FieldValue::to_json).collect())
            }
            FieldValue::Object(entries) => Value::Object(
                entries
                    .iter()
                    .map(|(key, value)| (key.clone(), value.to_json()))
                    .collect(),
            ),
        }
    }

    fn text(value: &str) -> FieldValue {
        FieldValue::Text(value.to_string())
    }
}

/// `formatFieldValue`. `field_type` of `None` is upstream's `undefined`
/// (the only case `parseFilter` itself reaches). Errors are NestJS
/// `BadRequestException`s (message only).
pub fn format_field_value(
    value: &str,
    field_type: Option<&FieldType>,
    comparator: Option<&str>,
) -> Result<FieldValue, PortError> {
    if let Some(comparator) = comparator {
        if comparator == "in" || comparator == "containsAny" {
            let chars: Vec<char> = value.chars().collect();
            if chars.first() != Some(&'[') || chars.last() != Some(&']') {
                return Err(PortError::BadRequest(format!(
                    "'filter' invalid for '{comparator}' operator. Received '{value}' but array value expected eg: 'field[{comparator}]:[value_1,value_2]'"
                )));
            }
            // value.substring(1, value.length - 1), format-field-values.util.ts:20
            let string_values = js_substring(value, 1.0, value.encode_utf16().count() as f64 - 1.0);
            return Ok(FieldValue::Array(
                split_filter_array_items(&string_values)
                    .iter()
                    .map(|item| format_field_value(item, field_type, None))
                    .collect::<Result<Vec<_>, _>>()?,
            ));
        }
        if comparator == "is" {
            return Ok(FieldValue::text(value));
        }
    }

    match field_type {
        Some(FieldType::Numeric) => Ok(FieldValue::Number(js_parse_int(value))),
        Some(FieldType::Number) | Some(FieldType::Position) => {
            Ok(FieldValue::Number(js_parse_float(value)))
        }
        Some(FieldType::Boolean) => Ok(FieldValue::Bool(value.to_lowercase() == "true")),
        _ => {
            let chars: Vec<char> = value.chars().collect();
            let first_is_quote = matches!(chars.first(), Some('"') | Some('\''));
            let last_is_quote = matches!(chars.last(), Some('"') | Some('\''));
            if first_is_quote && last_is_quote {
                // value.substring(1, value.length - 1), format-field-values.util.ts:43:
                // for a value of ONE quote character the arguments swap (1, 0)
                // and the quote itself comes back.
                return Ok(FieldValue::Text(js_substring(
                    value,
                    1.0,
                    value.encode_utf16().count() as f64 - 1.0,
                )));
            }
            Ok(FieldValue::text(value))
        }
    }
}

/// `parseFilter`: the recursive parser. Malformed conditions are NestJS
/// `BadRequestException`s; the `not` arity error is a
/// `RestInputRequestParserException` INVALID_FILTER_QUERY_PARAM.
pub fn parse_filter(filter_query: &str) -> Result<FieldValue, PortError> {
    if let Some(conjunction) = root_filter_conjunction_regex()
        .captures(filter_query)
        .and_then(|captures| captures.get(1))
        .map(|group| group.as_str())
    {
        let sub_result: Vec<FieldValue> = parse_filter_content(filter_query)
            .iter()
            .map(|element| parse_filter(element))
            .collect::<Result<Vec<_>, _>>()?;

        let result = if conjunction == "not" {
            if sub_result.len() > 1 {
                return Err(PortError::RestInputRequestParser(
                    RestInputRequestParserException::new(
                        "'filter' invalid. 'not' conjunction should contain only 1 condition. eg: not(field[eq]:1)",
                        RestInputRequestParserExceptionCode::InvalidFilterQueryParam,
                    ),
                ));
            }
            // `parse_filter_content` always yields at least one element, so the
            // fallback is unreachable (JS would give `subResult[0]`).
            vec![(
                conjunction.to_string(),
                sub_result
                    .into_iter()
                    .next()
                    .unwrap_or_else(|| FieldValue::Array(Vec::new())),
            )]
        } else {
            vec![(conjunction.to_string(), FieldValue::Array(sub_result))]
        };

        return Ok(FieldValue::Object(result));
    }

    let base = parse_base_filter(filter_query)?;
    let formatted_value = format_field_value(&base.value, None, Some(&base.comparator))?;

    // fields.reverse().reduce((acc, field) => ({ [field]: acc }), {
    //   [comparator]: formattedValue })
    let mut acc = vec![(base.comparator.clone(), formatted_value)];
    for field in base.fields.iter().rev() {
        acc = vec![(field.clone(), FieldValue::Object(acc))];
    }

    Ok(FieldValue::Object(acc))
}

/// `parseFilterRestRequest`: the Express request's `filter` query value.
/// `None` (absent) or any non-string value upstream returns `{}`; here the
/// caller already holds a string.
pub fn parse_filter_rest_request(filter_query: Option<&str>) -> Result<FieldValue, PortError> {
    let Some(filter_query) = filter_query else {
        return Ok(FieldValue::Object(Vec::new()));
    };

    check_filter_query(filter_query)?;

    let filter_query = add_default_conjunction_if_missing(filter_query);

    parse_filter(&filter_query)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    // parse-base-filter.util.spec.ts: all 5 cases.
    #[test]
    fn spec_parse_base_filter() {
        assert_eq!(
            parse_base_filter("price[lte]:100").unwrap(),
            BaseFilter {
                fields: vec!["price".to_string()],
                comparator: "lte".to_string(),
                value: "100".to_string(),
            }
        );
        assert_eq!(
            parse_base_filter("date[gt]:2023-12-01T14:23:23.914Z").unwrap(),
            BaseFilter {
                fields: vec!["date".to_string()],
                comparator: "gt".to_string(),
                value: "2023-12-01T14:23:23.914Z".to_string(),
            }
        );
        assert_eq!(
            parse_base_filter("fieldNumber[gt]:valStart]:[valEnd").unwrap(),
            BaseFilter {
                fields: vec!["fieldNumber".to_string()],
                comparator: "gt".to_string(),
                value: "valStart]:[valEnd".to_string(),
            }
        );
        assert_eq!(
            parse_base_filter(r#"person.createdAt[gt]:"2023-12-01T14:23:23.914Z""#).unwrap(),
            BaseFilter {
                fields: vec!["person".to_string(), "createdAt".to_string()],
                comparator: "gt".to_string(),
                value: r#""2023-12-01T14:23:23.914Z""#.to_string(),
            }
        );
        assert_eq!(
            parse_base_filter(
                r#"person.createdAt[in]:["2023-12-01T14:23:23.914Z","2024-12-01T14:23:23.914Z"]"#
            )
            .unwrap(),
            BaseFilter {
                fields: vec!["person".to_string(), "createdAt".to_string()],
                comparator: "in".to_string(),
                value: r#"["2023-12-01T14:23:23.914Z","2024-12-01T14:23:23.914Z"]"#.to_string(),
            }
        );
    }

    // Own: the two BadRequest messages of parseBaseFilter.
    #[test]
    fn parse_base_filter_errors() {
        assert_eq!(
            parse_base_filter("price:100").unwrap_err().message(),
            "'filter' invalid for 'price:100'. eg: price[gte]:10"
        );
        assert_eq!(
            parse_base_filter("price[approx]:100")
                .unwrap_err()
                .message(),
            "'filter' invalid for 'price[approx]:100', comparator approx not in eq, neq, in, \
             containsAny, is, gt, gte, lt, lte, startsWith, endsWith, like, ilike"
        );
    }

    // format-field-values.util.spec.ts: both cases.
    #[test]
    fn spec_format_field_value() {
        assert_eq!(
            format_field_value("1", Some(&FieldType::Number), None)
                .unwrap()
                .to_json(),
            json!(1)
        );
        assert!(matches!(
            format_field_value("a", Some(&FieldType::Number), None).unwrap(),
            FieldValue::Number(n) if n.is_nan()
        ));
        assert_eq!(
            format_field_value("true", Some(&FieldType::Boolean), None)
                .unwrap()
                .to_json(),
            json!(true)
        );
        assert_eq!(
            format_field_value("True", Some(&FieldType::Boolean), None)
                .unwrap()
                .to_json(),
            json!(true)
        );
        assert_eq!(
            format_field_value("false", Some(&FieldType::Boolean), None)
                .unwrap()
                .to_json(),
            json!(false)
        );
        assert_eq!(
            format_field_value("value", Some(&FieldType::Text), None)
                .unwrap()
                .to_json(),
            json!("value")
        );
        assert_eq!(
            format_field_value(r#""value""#, Some(&FieldType::Text), None)
                .unwrap()
                .to_json(),
            json!("value")
        );
        assert_eq!(
            format_field_value("'value'", Some(&FieldType::Text), None)
                .unwrap()
                .to_json(),
            json!("value")
        );
        assert_eq!(
            format_field_value("value", Some(&FieldType::DateTime), None)
                .unwrap()
                .to_json(),
            json!("value")
        );
        assert_eq!(
            format_field_value(r#""value""#, Some(&FieldType::DateTime), None)
                .unwrap()
                .to_json(),
            json!("value")
        );
        assert_eq!(
            format_field_value("'value'", Some(&FieldType::DateTime), None)
                .unwrap()
                .to_json(),
            json!("value")
        );
        assert_eq!(
            format_field_value(
                r#"["2023-12-01T14:23:23.914Z","2024-12-01T14:23:23.914Z"]"#,
                None,
                Some("in")
            )
            .unwrap()
            .to_json(),
            json!(["2023-12-01T14:23:23.914Z", "2024-12-01T14:23:23.914Z"])
        );
        assert_eq!(
            format_field_value("[1,2]", Some(&FieldType::Number), Some("in"))
                .unwrap()
                .to_json(),
            json!([1, 2])
        );
        assert_eq!(
            format_field_value("2024-12-01T14:23:23.914Z", None, Some("in"))
                .unwrap_err()
                .message(),
            "'filter' invalid for 'in' operator. Received '2024-12-01T14:23:23.914Z' but array value expected eg: 'field[in]:[value_1,value_2]'"
        );
        assert_eq!(
            format_field_value(
                r#"["2023-12-01T14:23:23.914Z","2024-12-01T14:23:23.914Z"]"#,
                None,
                Some("containsAny")
            )
            .unwrap()
            .to_json(),
            json!(["2023-12-01T14:23:23.914Z", "2024-12-01T14:23:23.914Z"])
        );
        assert_eq!(
            format_field_value("[1,2]", Some(&FieldType::Number), Some("containsAny"))
                .unwrap()
                .to_json(),
            json!([1, 2])
        );
        assert_eq!(
            format_field_value("2024-12-01T14:23:23.914Z", None, Some("containsAny"))
                .unwrap_err()
                .message(),
            "'filter' invalid for 'containsAny' operator. Received '2024-12-01T14:23:23.914Z' but array value expected eg: 'field[containsAny]:[value_1,value_2]'"
        );
    }

    #[test]
    fn spec_format_field_value_keeps_commas_within_quoted_array_items() {
        assert_eq!(
            format_field_value(
                r#"["Acme, Inc.","Globex"]"#,
                Some(&FieldType::Text),
                Some("in")
            )
            .unwrap()
            .to_json(),
            json!(["Acme, Inc.", "Globex"])
        );
        assert_eq!(
            format_field_value(r#"['Acme, Inc.',"O'Brien"]"#, None, Some("containsAny"))
                .unwrap()
                .to_json(),
            json!(["Acme, Inc.", "O'Brien"])
        );
    }

    // Own: `is` keeps the raw value, NUMERIC goes through parseInt.
    #[test]
    fn format_field_value_keeps_is_raw_and_parses_numeric() {
        assert_eq!(
            format_field_value("NOT_NULL", None, Some("is"))
                .unwrap()
                .to_json(),
            json!("NOT_NULL")
        );
        // parseInt: numeric prefix, '0x10' is 16.
        assert_eq!(
            format_field_value("0x10", Some(&FieldType::Numeric), None)
                .unwrap()
                .to_json(),
            json!(16)
        );
        assert_eq!(
            format_field_value("12abc", Some(&FieldType::Numeric), None)
                .unwrap()
                .to_json(),
            json!(12)
        );
    }

    // parse-filter.util.spec.ts: all 6 cases, compared as JSON.
    #[test]
    fn spec_parse_filter_test_1() {
        assert_eq!(
            parse_filter("and(fieldNumber[eq]:1,fieldNumber[eq]:2)")
                .unwrap()
                .to_json(),
            json!({"and": [{"fieldNumber": {"eq": "1"}}, {"fieldNumber": {"eq": "2"}}]})
        );
    }

    #[test]
    fn spec_parse_filter_test_2() {
        assert_eq!(
            parse_filter("and(fieldNumber[eq]:1,or(fieldNumber[eq]:2,fieldNumber[eq]:3))")
                .unwrap()
                .to_json(),
            json!({"and": [
                {"fieldNumber": {"eq": "1"}},
                {"or": [{"fieldNumber": {"eq": "2"}}, {"fieldNumber": {"eq": "3"}}]}
            ]})
        );
    }

    #[test]
    fn spec_parse_filter_test_3() {
        assert_eq!(
            parse_filter(
                "and(fieldNumber[eq]:1,or(fieldNumber[eq]:2,fieldNumber[eq]:3,and(fieldNumber[eq]:6,fieldNumber[eq]:7)),or(fieldNumber[eq]:4,fieldNumber[eq]:5))"
            )
            .unwrap()
            .to_json(),
            json!({"and": [
                {"fieldNumber": {"eq": "1"}},
                {"or": [
                    {"fieldNumber": {"eq": "2"}},
                    {"fieldNumber": {"eq": "3"}},
                    {"and": [{"fieldNumber": {"eq": "6"}}, {"fieldNumber": {"eq": "7"}}]}
                ]},
                {"or": [{"fieldNumber": {"eq": "4"}}, {"fieldNumber": {"eq": "5"}}]}
            ]})
        );
    }

    #[test]
    fn spec_parse_filter_test_4() {
        assert_eq!(
            parse_filter(
                r#"and(fieldText[gt]:"val,ue",or(fieldNumber[is]:NOT_NULL,not(fieldText[startsWith]:"val"),and(fieldNumber[eq]:6,fieldText[ilike]:"%val%")),or(fieldNumber[eq]:4,fieldText[is]:NULL))"#
            )
            .unwrap()
            .to_json(),
            json!({"and": [
                {"fieldText": {"gt": "val,ue"}},
                {"or": [
                    {"fieldNumber": {"is": "NOT_NULL"}},
                    {"not": {"fieldText": {"startsWith": "val"}}},
                    {"and": [{"fieldNumber": {"eq": "6"}}, {"fieldText": {"ilike": "%val%"}}]}
                ]},
                {"or": [{"fieldNumber": {"eq": "4"}}, {"fieldText": {"is": "NULL"}}]}
            ]})
        );
    }

    #[test]
    fn spec_parse_filter_handles_not() {
        assert_eq!(
            parse_filter("and(fieldNumber[eq]:1,not(fieldNumber[eq]:2))")
                .unwrap()
                .to_json(),
            json!({"and": [{"fieldNumber": {"eq": "1"}}, {"not": {"fieldNumber": {"eq": "2"}}}]})
        );
    }

    #[test]
    fn spec_parse_filter_apostrophes_and_commas() {
        assert_eq!(
            parse_filter(
                r#"and(name.lastName[eq]:"O'Brien",city[eq]:"Paris",name[in]:["Acme, Inc.","Globex"])"#
            )
            .unwrap()
            .to_json(),
            json!({"and": [
                {"name": {"lastName": {"eq": "O'Brien"}}},
                {"city": {"eq": "Paris"}},
                {"name": {"in": ["Acme, Inc.", "Globex"]}}
            ]})
        );
    }

    // Own: the `not` arity error keeps its code and friendly message.
    #[test]
    fn parse_filter_rejects_not_with_several_conditions() {
        let error = match parse_filter("not(a[eq]:1,b[eq]:2)").unwrap_err() {
            PortError::RestInputRequestParser(error) => error,
            other => panic!("wrong error: {other:?}"),
        };
        assert_eq!(
            error.message(),
            "'filter' invalid. 'not' conjunction should contain only 1 condition. eg: not(field[eq]:1)"
        );
        assert_eq!(
            error.code(),
            &RestInputRequestParserExceptionCode::InvalidFilterQueryParam
        );
    }

    // parse-filter-rest-request.util.ts has no spec of its own.
    #[test]
    fn parse_filter_rest_request_handles_absent_check_and_default() {
        assert_eq!(
            parse_filter_rest_request(None).unwrap().to_json(),
            json!({})
        );
        // A bare predicate gets the default conjunction.
        assert_eq!(
            parse_filter_rest_request(Some("fieldNumber[eq]:1"))
                .unwrap()
                .to_json(),
            json!({"and": [{"fieldNumber": {"eq": "1"}}]})
        );
        // The check runs first.
        let error = parse_filter_rest_request(Some("(")).unwrap_err();
        assert_eq!(
            error.message(),
            "'filter' invalid. 1 close bracket is missing in the query"
        );
    }

    // ---- golden replay (eck/contract/js-golden/rest-filter-parser.json)

    /// A parsed filter in the tagged form of the golden files (NaN stays NaN).
    fn tagged(value: &FieldValue) -> Value {
        match value {
            FieldValue::Text(text) => json!(text),
            FieldValue::Number(number) => crate::golden::num(*number),
            FieldValue::Bool(boolean) => json!(boolean),
            FieldValue::Array(items) => Value::Array(items.iter().map(tagged).collect()),
            FieldValue::Object(entries) => Value::Object(
                entries
                    .iter()
                    .map(|(key, item)| (key.clone(), tagged(item)))
                    .collect(),
            ),
        }
    }

    fn thrown(error: &PortError) -> crate::golden::Outcome {
        crate::golden::Outcome::Throws {
            message: error.message().to_string(),
            code: error.code().map(String::from),
            user_friendly_message: error.user_friendly_message().map(String::from),
        }
    }

    #[test]
    fn golden_rest_filter_parser() {
        use crate::golden::{self, Outcome};

        let golden = golden::load(include_str!(
            "../../../contract/js-golden/rest-filter-parser.json"
        ));
        let stats = golden::replay("rest-filter-parser", &golden, |row| {
            let result = match row.function.as_deref() {
                Some("parseFilterRestRequest") => {
                    // a missing or non-string `filter` is `undefined` for the port
                    let filter = row
                        .input
                        .get("query")
                        .and_then(|query| query.get("filter"))
                        .and_then(|filter| filter.as_str());
                    parse_filter_rest_request(filter).map(|v| tagged(&v))
                }
                Some("parseFilter") => match row.input.as_str() {
                    Some(text) => parse_filter(text).map(|v| tagged(&v)),
                    None => return Outcome::Unsupported("input is not a string".into()),
                },
                Some("parseBaseFilter") => match row.input.as_str() {
                    Some(text) => parse_base_filter(text).map(|base| {
                        json!({"fields": base.fields, "comparator": base.comparator, "value": base.value})
                    }),
                    None => return Outcome::Unsupported("input is not a string".into()),
                },
                Some("formatFieldValue") => {
                    let Some(value) = row.input.get("value").and_then(|v| v.as_str()) else {
                        return Outcome::Unsupported("value is not a string".into());
                    };
                    let field_type = row
                        .input
                        .get("fieldType")
                        .and_then(|v| v.as_str())
                        .map(FieldType::from_upstream);
                    let comparator = row.input.get("comparator").and_then(|v| v.as_str());
                    format_field_value(value, field_type.as_ref(), comparator)
                        .map(|v| tagged(&v))
                }
                other => return Outcome::Unsupported(format!("function {other:?}")),
            };
            match result {
                Ok(value) => Outcome::Output(value),
                Err(error) => thrown(&error),
            }
        });
        assert_eq!(stats.replayed, 2513);
    }

    #[test]
    fn format_field_value_of_one_quote_character_returns_the_quote() {
        // value.substring(1, value.length - 1) swaps its arguments for length 1
        // (format-field-values.util.ts:43; rest-filter-parser.json formatFieldValue rows)
        assert_eq!(
            tagged(&format_field_value("\"", None, None).unwrap()),
            json!("\"")
        );
        assert_eq!(
            tagged(&format_field_value("'", None, None).unwrap()),
            json!("'")
        );
        assert_eq!(
            tagged(&format_field_value("''", None, None).unwrap()),
            json!("")
        );
    }

    #[test]
    fn parse_base_filter_regex_rejects_line_terminators_like_js_dot() {
        for separator in ["\r", "\u{2028}", "\u{2029}", "\n"] {
            let filter = format!("a{separator}b[eq]:1");
            assert!(parse_base_filter(&filter).is_err(), "{filter:?}");
        }
    }
}
