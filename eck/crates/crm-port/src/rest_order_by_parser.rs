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

/// `parseOrderBy`: the common parser. `order_by_query` of `None` is a query
/// parameter that is absent (or not a string upstream).
pub fn parse_order_by(
    order_by_query: Option<&str>,
) -> Result<Vec<Value>, RestInputRequestParserException> {
    let Some(order_by_query) = order_by_query else {
        return Ok(add_default_order_by_id(vec![json!({})]));
    };

    let mut result: Vec<Value> = Vec::new();

    for order_by_item in order_by_query.split(',') {
        let (item_fields, item_direction): (&str, OrderByDirection) = if order_by_item.contains('[')
            && order_by_item.contains(']')
        {
            // JS `const [a, b] = item.split('[')` keeps the FIRST '['
            // split and discards the rest; `replace(']', '')` removes
            // the FIRST ']' only.
            let mut parts = order_by_item.splitn(2, '[');
            let field_name = parts.next().unwrap_or("");
            let direction_with_right_bracket = parts.next().unwrap_or("");
            let direction = direction_with_right_bracket.replacen(']', "", 1);

            let Some(parsed) = OrderByDirection::from_code(direction.as_str()) else {
                return Err(RestInputRequestParserException::new(
                        format!(
                            "'order_by' direction '{direction}' invalid. Allowed values are {}. eg: ?order_by=field_1[AscNullsFirst],field_2[DescNullsLast],field_3",
                            order_by_direction_all_string()
                        ),
                        RestInputRequestParserExceptionCode::InvalidOrderByQueryParam,
                    ));
            };
            (field_name, parsed)
        } else {
            (order_by_item, DEFAULT_ORDER_DIRECTION)
        };

        // fields.split('.').reverse().reduce: the deepest field carries the
        // direction, the others wrap it.
        let mut field_result: Option<(String, Value)> = None;
        for field in item_fields.split('.').rev() {
            field_result = Some(match field_result {
                Some((key, value)) => (
                    field.to_string(),
                    Value::Object(one_key_object(&key, value)),
                ),
                None => (
                    field.to_string(),
                    Value::String(item_direction.as_str().to_string()),
                ),
            });
        }
        if let Some((key, value)) = field_result {
            result.push(Value::Object(one_key_object(&key, value)));
        } else {
            // item_fields was empty: an empty field-result object
            // contributes no keys, as upstream's `Object.keys({}).map`.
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
}
