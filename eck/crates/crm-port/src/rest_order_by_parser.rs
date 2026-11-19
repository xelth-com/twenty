//! Q-009 `rest_order_by_parser`: `order_by=field_1[AscNullsFirst],...` to
//! the nested order-by list.
//!
//! Ports, file by file (all under
//! `packages/twenty-server/src/engine/api/rest/input-request-parsers/`):
//!
//! - `order-by-parser-utils/add-default-order-by-id.util.ts` ->
//!   [`add_default_order_by_id`]
//! - `order-by-parser-utils/utils/parse-order-by-rest-request-common.util.ts`
//!   -> [`parse_order_by`]
//! - `order-by-parser-utils/parse-order-by-rest-request.util.ts` ->
//!   [`parse_order_by_rest_request`]
//! - `order-by-with-group-by-parser-utils/parse-order-by-for-records-rest-request.util.ts`
//!   -> [`parse_order_by_for_records_with_group_by_rest_request`]
//!
//! The order-by list is `Vec<serde_json::Value>` of single-key objects; the
//! `{}` entry of the no-parameter case is kept in the output exactly as
//! upstream does (the later code ignores it).

use crate::port_errors::{RestInputRequestParserException, RestInputRequestParserExceptionCode};
use crate::query_constants::OrderByDirection;
use serde_json::{json, Map, Value};

/// `DEFAULT_ORDER_DIRECTION` (module-local upstream).
const DEFAULT_ORDER_DIRECTION: OrderByDirection = OrderByDirection::AscNullsFirst;

fn order_by_direction_all_string() -> String {
    OrderByDirection::ALL
        .iter()
        .map(|direction| format!("'{}'", direction.as_str()))
        .collect::<Vec<_>>()
        .join(", ")
}

/// `addDefaultOrderById`: appends `{id: AscNullsLast}` unless some entry
/// already has an `id` key.
pub fn add_default_order_by_id(order_by: Vec<Value>) -> Vec<Value> {
    let has_id_order = order_by.iter().any(|entry| {
        entry
            .as_object()
            .is_some_and(|object| object.contains_key("id"))
    });

    if has_id_order {
        order_by
    } else {
        let mut order_by = order_by;
        order_by.push(json!({"id": OrderByDirection::AscNullsLast.as_str()}));
        order_by
    }
}

/// Every own property name of `Object.prototype` (Node v24.13.0,
/// `Object.getOwnPropertyNames(Object.prototype)`): `direction in
/// OrderByDirection` is the `in` operator, which also finds inherited
/// properties, so each of these passes the direction check upstream
/// (parse-order-by-rest-request-common.util.ts:35) and becomes the direction
/// string in the output (`a[toString]` -> `{"a": "toString"}`).
const OBJECT_PROTOTYPE_PROPERTY_NAMES: &[&str] = &[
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

/// `direction in OrderByDirection`.
fn is_allowed_direction(direction: &str) -> bool {
    OrderByDirection::from_code(direction).is_some()
        || OBJECT_PROTOTYPE_PROPERTY_NAMES.contains(&direction)
}

/// `parseOrderBy`: the common parser. `order_by_query` of `None` is a query
/// parameter that is absent (or not a string upstream).
///
/// Reproduced from the source, rows of `rest-order-by-parser.json` checked:
/// `const [fieldName, directionWithRightBracket] = orderByItem.split('[')`
/// keeps the FIRST and SECOND element of the split (anything after a second
/// `[` is dropped: `a[AscNullsFirst[x]` has direction `AscNullsFirst`, and
/// `a[b[c]` has direction `b`); `replace(']', '')` removes the first `]`
/// only; the direction check is the `in` operator (see
/// [`OBJECT_PROTOTYPE_PROPERTY_NAMES`]); and `fieldResult['__proto__'] =
/// 'Asc...'` assigns a string to the prototype slot, which JS ignores and
/// creates no key (a `__proto__` key built by `{ [field]: fieldResult }`
/// is a real own key).
pub fn parse_order_by(
    order_by_query: Option<&str>,
) -> Result<Vec<Value>, RestInputRequestParserException> {
    let Some(order_by_query) = order_by_query else {
        return Ok(add_default_order_by_id(vec![json!({})]));
    };

    let mut result: Vec<Value> = Vec::new();

    for order_by_item in order_by_query.split(',') {
        let (item_fields, item_direction): (&str, String) = if order_by_item.contains('[')
            && order_by_item.contains(']')
        {
            let mut parts = order_by_item.split('[');
            let field_name = parts.next().unwrap_or("");
            let direction_with_right_bracket = parts.next().unwrap_or("");
            let direction = direction_with_right_bracket.replacen(']', "", 1);

            if !is_allowed_direction(&direction) {
                return Err(RestInputRequestParserException::new(
                        format!(
                            "'order_by' direction '{direction}' invalid. Allowed values are {}. eg: ?order_by=field_1[AscNullsFirst],field_2[DescNullsLast],field_3",
                            order_by_direction_all_string()
                        ),
                        RestInputRequestParserExceptionCode::InvalidOrderByQueryParam,
                    ));
            }
            (field_name, direction)
        } else {
            (order_by_item, DEFAULT_ORDER_DIRECTION.as_str().to_string())
        };

        // fields.split('.').reverse().forEach: `None` is the empty object
        // `{}`; the deepest field carries the direction, the others wrap it.
        let mut field_result: Option<(String, Value)> = None;
        for field in item_fields.split('.').rev() {
            field_result = match field_result {
                Some((key, value)) => Some((
                    field.to_string(),
                    Value::Object(one_key_object(&key, value)),
                )),
                // `fieldResult['__proto__'] = 'AscNullsFirst'` sets no key
                None if field == "__proto__" => None,
                None => Some((field.to_string(), Value::String(item_direction.clone()))),
            };
        }
        // Object.keys(fieldResult).map(...): at most one key
        if let Some((key, value)) = field_result {
            result.push(Value::Object(one_key_object(&key, value)));
        }
    }

    Ok(add_default_order_by_id(result))
}

/// `parseOrderByRestRequest`: the `order_by` query parameter.
pub fn parse_order_by_rest_request(
    order_by_query: Option<&str>,
) -> Result<Vec<Value>, RestInputRequestParserException> {
    parse_order_by(order_by_query)
}

/// `parseOrderByForRecordsWithGroupByRestRequest`: the `order_by_for_records`
/// query parameter, through the same common parser.
pub fn parse_order_by_for_records_with_group_by_rest_request(
    order_by_for_records_query: Option<&str>,
) -> Result<Vec<Value>, RestInputRequestParserException> {
    parse_order_by(order_by_for_records_query)
}

fn one_key_object(key: &str, value: Value) -> Map<String, Value> {
    let mut map = Map::new();
    map.insert(key.to_string(), value);
    map
}

#[cfg(test)]
mod tests {
    use super::*;

    // parse-order-by-rest-request.util.spec.ts: all 7 cases.
    #[test]
    fn spec_returns_default_when_order_by_missing() {
        assert_eq!(
            parse_order_by_rest_request(None).unwrap(),
            vec![json!({}), json!({"id": "AscNullsLast"})]
        );
    }

    #[test]
    fn spec_parses_directions() {
        assert_eq!(
            parse_order_by_rest_request(Some(
                "fieldNumber[AscNullsFirst],fieldText[DescNullsLast]"
            ))
            .unwrap(),
            vec![
                json!({"fieldNumber": "AscNullsFirst"}),
                json!({"fieldText": "DescNullsLast"}),
                json!({"id": "AscNullsLast"}),
            ]
        );
    }

    #[test]
    fn spec_defaults_the_direction_when_missing() {
        assert_eq!(
            parse_order_by_rest_request(Some("fieldNumber")).unwrap(),
            vec![
                json!({"fieldNumber": "AscNullsFirst"}),
                json!({"id": "AscNullsLast"}),
            ]
        );
    }

    #[test]
    fn spec_handles_composite_fields() {
        assert_eq!(
            parse_order_by_rest_request(Some("fieldCurrency.amountMicros")).unwrap(),
            vec![
                json!({"fieldCurrency": {"amountMicros": "AscNullsFirst"}}),
                json!({"id": "AscNullsLast"}),
            ]
        );
    }

    #[test]
    fn spec_handles_composite_fields_with_direction() {
        assert_eq!(
            parse_order_by_rest_request(Some("fieldCurrency.amountMicros[DescNullsLast]")).unwrap(),
            vec![
                json!({"fieldCurrency": {"amountMicros": "DescNullsLast"}}),
                json!({"id": "AscNullsLast"}),
            ]
        );
    }

    #[test]
    fn spec_handles_multiple_composite_fields() {
        assert_eq!(
            parse_order_by_rest_request(Some(
                "fieldCurrency.amountMicros[DescNullsLast],fieldText.label[AscNullsLast]"
            ))
            .unwrap(),
            vec![
                json!({"fieldCurrency": {"amountMicros": "DescNullsLast"}}),
                json!({"fieldText": {"label": "AscNullsLast"}}),
                json!({"id": "AscNullsLast"}),
            ]
        );
    }

    #[test]
    fn spec_throws_for_invalid_direction() {
        let error = parse_order_by_rest_request(Some("fieldText[invalid]")).unwrap_err();
        assert_eq!(
            error.message(),
            "'order_by' direction 'invalid' invalid. Allowed values are 'AscNullsFirst', \
             'AscNullsLast', 'DescNullsFirst', 'DescNullsLast'. eg: \
             ?order_by=field_1[AscNullsFirst],field_2[DescNullsLast],field_3"
        );
        assert_eq!(
            error.code(),
            &RestInputRequestParserExceptionCode::InvalidOrderByQueryParam
        );
    }

    // Own: an existing id ordering wins (no duplicate tie-breaker appended),
    // including through a composite wrapper; order_by_for_records shares the
    // parser.
    #[test]
    fn keeps_an_existing_id_order_and_shares_the_parser() {
        assert_eq!(
            parse_order_by(Some("id[DescNullsFirst]")).unwrap(),
            vec![json!({"id": "DescNullsFirst"})]
        );
        assert_eq!(
            parse_order_by_for_records_with_group_by_rest_request(Some("fieldNumber")).unwrap(),
            vec![
                json!({"fieldNumber": "AscNullsFirst"}),
                json!({"id": "AscNullsLast"}),
            ]
        );
        // An id nested in a composite does NOT count (top-level keys only).
        assert_eq!(
            parse_order_by(Some("field.id")).unwrap(),
            vec![
                json!({"field": {"id": "AscNullsFirst"}}),
                json!({"id": "AscNullsLast"}),
            ]
        );
    }

    // ---- golden replay (eck/contract/js-golden/rest-order-by-parser.json)

    #[test]
    fn golden_rest_order_by_parser() {
        use crate::golden::{self, query_param, Outcome};

        let golden = golden::load(include_str!(
            "../../../contract/js-golden/rest-order-by-parser.json"
        ));
        let stats = golden::replay("rest-order-by-parser", &golden, |row| {
            let (key, parse): (&str, fn(Option<&str>) -> _) = match row.function.as_deref() {
                Some("parseOrderByRestRequest") => ("order_by", parse_order_by_rest_request),
                Some("parseOrderByForRecordsWithGroupByRestRequest") => (
                    "order_by_for_records",
                    parse_order_by_for_records_with_group_by_rest_request,
                ),
                other => return Outcome::Unsupported(format!("function {other:?}")),
            };
            let query = match query_param(&row.input, key) {
                Ok(query) => query,
                Err(why) => return Outcome::Unsupported(why),
            };
            // `typeof orderByQuery !== 'string'` (an array, an object, a
            // number ...) takes the default branch, like an absent value
            match parse(query.as_ref().and_then(|value| value.as_str())) {
                Ok(list) => Outcome::Output(Value::Array(list)),
                Err(error) => Outcome::Throws {
                    message: error.message().to_string(),
                    code: Some(error.code().as_str().to_string()),
                    user_friendly_message: Some(error.user_friendly_message().to_string()),
                },
            }
        });
        assert_eq!(stats.replayed, 1233);
    }

    #[test]
    fn split_on_left_bracket_keeps_the_second_element_only() {
        // `const [fieldName, directionWithRightBracket] = item.split('[')`
        // (parse-order-by-rest-request-common.util.ts:31)
        assert_eq!(
            parse_order_by(Some("a[AscNullsFirst[x]")).unwrap(),
            vec![json!({"a": "AscNullsFirst"}), json!({"id": "AscNullsLast"})]
        );
        // `replace(']', '')` removes the first `]` only: the direction is `AscNullsFirst]`
        let error = parse_order_by(Some("a[AscNullsFirst]]")).unwrap_err();
        assert!(
            error
                .message()
                .starts_with("'order_by' direction 'AscNullsFirst]' invalid."),
            "{}",
            error.message()
        );
        // the second element is `b` for `a[b[c]`
        let error = parse_order_by(Some("a[b[c]")).unwrap_err();
        assert!(error
            .message()
            .starts_with("'order_by' direction 'b' invalid."));
    }

    #[test]
    fn object_prototype_names_pass_the_in_operator_check() {
        // `direction in OrderByDirection` finds inherited properties
        assert_eq!(
            parse_order_by(Some("a[toString]")).unwrap(),
            vec![json!({"a": "toString"}), json!({"id": "AscNullsLast"})]
        );
        // an own `__proto__` key is created only by the wrapping `{[field]: ..}`
        assert_eq!(
            parse_order_by(Some("__proto__.a")).unwrap(),
            vec![
                json!({"__proto__": {"a": "AscNullsFirst"}}),
                json!({"id": "AscNullsLast"})
            ]
        );
        // assigning to `__proto__` creates no key at all
        assert_eq!(
            parse_order_by(Some("__proto__")).unwrap(),
            vec![json!({"id": "AscNullsLast"})]
        );
    }
}
