//! Q-027 `nested_relation_query_args`: the arguments of a nested relation selection.
//!
//! Ports:
//! - `packages/twenty-server/src/engine/api/common/common-nested-relations-processor/utils/extract-nested-relation-query-args.util.ts`
//!   -> [`extract_nested_relation_query_args`]
//! - `packages/twenty-server/src/engine/api/common/common-args-processors/order-by-arg-processor/order-by-arg-processor.service.ts`
//!   (`OrderByArgProcessorService.process`) and
//!   `.../order-by-with-group-by-arg-processor/order-by-with-group-by-arg-processor.service.ts`
//!   (`OrderByWithGroupByArgProcessorService.process`) -> [`process_order_by`] (the two are the same
//!   one-method function: `Array.isArray(orderBy) || !isDefined(orderBy) ? orderBy : [orderBy]`)
//! - `.../types/nested-relation-query-args.type.ts` -> [`NestedRelationQueryArgs`] (without
//!   `nestedRelationQueryArgsByFieldName`, which this function does not build)
//!
//! The arguments arrive as the list of `(name, value)` pairs of `Object.keys(graphqlArguments)` in
//! JS own-key order: a key whose value is `undefined` is a PRESENT key (it still counts as an unknown
//! argument when its name is not allowed), which a `serde_json::Map` cannot express, hence
//! [`JsValue`] values. `isDefined` is `!isUndefined && !isNull` (twenty-shared `isDefined.ts:3-5`),
//! `isPlainObject` is `typeof value === 'object' && value !== null && !Array.isArray(value)`.
//!
//! Replayed: `nested-relation-query-args.json` (upstream's real functions).
//!
//! Not covered: values that are not JSON (`Date`, `Map`, functions).

use crate::js::JsValue;
use crate::port_errors::{
    CommonQueryRunnerException, CommonQueryRunnerExceptionCode, STANDARD_ERROR_MESSAGE,
};
use serde_json::Value;

/// `ALLOWED_ARGUMENT_NAMES`: `last`, `before`, `after` and `offset` are accepted and ignored.
const ALLOWED_ARGUMENT_NAMES: [&str; 7] = [
    "filter", "orderBy", "first", "last", "before", "after", "offset",
];

/// `ExtractedNestedRelationQueryArgs`: `None` is `undefined`.
#[derive(Debug, Clone, PartialEq)]
pub struct NestedRelationQueryArgs {
    pub filter: Option<Value>,
    /// Always a list after [`process_order_by`].
    pub order_by: Option<Value>,
    pub first: Option<f64>,
}

fn throw_invalid_query_input(message: &str) -> CommonQueryRunnerException {
    CommonQueryRunnerException::new(
        message,
        CommonQueryRunnerExceptionCode::InvalidQueryInput,
        STANDARD_ERROR_MESSAGE,
    )
}

fn is_defined(value: &JsValue<'_>) -> bool {
    !matches!(value, JsValue::Undefined | JsValue::Null)
}

/// `OrderByArgProcessorService.process` / `OrderByWithGroupByArgProcessorService.process`: an array or an
/// undefined / null value is returned as it is (`null` stays `null`, `None` is `undefined`), any other value is
/// wrapped in a one-item list.
pub fn process_order_by(order_by: JsValue<'_>) -> Option<Value> {
    match order_by {
        JsValue::Array(items) => Some(Value::Array(items.to_vec())),
        JsValue::Undefined => None,
        JsValue::Null => Some(Value::Null),
        other => Some(Value::Array(vec![other.to_json()])),
    }
}

/// `extractNestedRelationQueryArgs`: see the module doc. The first argument name (in key order) that
/// is not allowed throws `Argument not allowed: <name>`; then `filter` must be a plain object,
/// `orderBy` an array or plain object (wrapped into a list), `first` a non-negative integer
/// (`typeof number && Number.isInteger && >= 0`, so `1.0` and `-0` pass); `null` and `undefined` mean
/// unset. Every rejection is INVALID_QUERY_INPUT.
pub fn extract_nested_relation_query_args(
    graphql_arguments: &[(String, JsValue<'_>)],
) -> Result<NestedRelationQueryArgs, CommonQueryRunnerException> {
    if let Some((unknown_argument_name, _)) = graphql_arguments
        .iter()
        .find(|(name, _)| !ALLOWED_ARGUMENT_NAMES.contains(&name.as_str()))
    {
        return Err(throw_invalid_query_input(&format!(
            "Argument not allowed: {unknown_argument_name}"
        )));
    }
    let argument = |name: &str| -> JsValue<'_> {
        graphql_arguments
            .iter()
            .find(|(key, _)| key == name)
            .map_or(JsValue::Undefined, |(_, value)| *value)
    };

    // parseFilter
    let filter_argument = argument("filter");
    let filter = if !is_defined(&filter_argument) {
        None
    } else if let JsValue::Object(_) = filter_argument {
        Some(filter_argument.to_json())
    } else {
        return Err(throw_invalid_query_input(
            "Invalid argument: \"filter\" must be an object",
        ));
    };

    // parseOrderBy
    let order_by_argument = argument("orderBy");
    let order_by = if !is_defined(&order_by_argument) {
        None
    } else if matches!(order_by_argument, JsValue::Array(_) | JsValue::Object(_)) {
        process_order_by(order_by_argument)
    } else {
        return Err(throw_invalid_query_input(
            "Invalid argument: \"orderBy\" must be an array",
        ));
    };

    // parseFirst
    let first_argument = argument("first");
    let first = if !is_defined(&first_argument) {
        None
    } else if let JsValue::Number(number) = first_argument {
        if number.is_finite() && number.fract() == 0.0 && number >= 0.0 {
            Some(number)
        } else {
            return Err(throw_invalid_query_input(
                "Invalid argument: \"first\" must be a non-negative integer",
            ));
        }
    } else {
        return Err(throw_invalid_query_input(
            "Invalid argument: \"first\" must be a non-negative integer",
        ));
    };

    Ok(NestedRelationQueryArgs {
        filter,
        order_by,
        first,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn args<'a>(pairs: Vec<(&'a str, JsValue<'a>)>) -> Vec<(String, JsValue<'a>)> {
        pairs
            .into_iter()
            .map(|(name, value)| (name.to_string(), value))
            .collect()
    }

    fn extract(value: &Value) -> Result<NestedRelationQueryArgs, CommonQueryRunnerException> {
        let Value::Object(map) = value else {
            panic!("an object")
        };
        let pairs: Vec<(String, JsValue<'_>)> = map
            .iter()
            .map(|(name, item)| (name.clone(), JsValue::from(item)))
            .collect();
        extract_nested_relation_query_args(&pairs)
    }

    // ---- extract-nested-relation-query-args.util.spec.ts: 6 `it` + 7 table rows = 13 cases -------

    #[test]
    fn returns_no_arguments_when_the_field_has_none() {
        assert_eq!(
            extract(&json!({})).unwrap(),
            NestedRelationQueryArgs {
                filter: None,
                order_by: None,
                first: None
            }
        );
    }

    #[test]
    fn extracts_filter_order_by_and_first() {
        assert_eq!(
            extract(&json!({
                "filter": {"status": {"eq": "OPEN"}},
                "orderBy": [{"dueAt": "AscNullsLast"}],
                "first": 1
            }))
            .unwrap(),
            NestedRelationQueryArgs {
                filter: Some(json!({"status": {"eq": "OPEN"}})),
                order_by: Some(json!([{"dueAt": "AscNullsLast"}])),
                first: Some(1.0),
            }
        );
    }

    #[test]
    fn wraps_a_single_order_by_object_in_a_list() {
        assert_eq!(
            extract(&json!({"orderBy": {"dueAt": "DescNullsLast"}}))
                .unwrap()
                .order_by,
            Some(json!([{"dueAt": "DescNullsLast"}]))
        );
    }

    #[test]
    fn accepts_first_zero() {
        assert_eq!(extract(&json!({"first": 0})).unwrap().first, Some(0.0));
    }

    #[test]
    fn treats_null_arguments_as_unset() {
        assert_eq!(
            extract(&json!({"filter": null, "orderBy": null, "first": null})).unwrap(),
            NestedRelationQueryArgs {
                filter: None,
                order_by: None,
                first: None
            }
        );
    }

    #[test]
    fn ignores_cursor_offset_and_unset_arguments() {
        let pairs = args(vec![
            ("after", JsValue::String("cursor")),
            ("before", JsValue::String("cursor")),
            ("last", JsValue::Number(2.0)),
            ("offset", JsValue::Number(1.0)),
            ("filter", JsValue::Undefined),
        ]);
        assert_eq!(
            extract_nested_relation_query_args(&pairs).unwrap(),
            NestedRelationQueryArgs {
                filter: None,
                order_by: None,
                first: None
            }
        );
    }

    #[test]
    fn rejects_each_invalid_argument_with_invalid_query_input() {
        let rows = [
            ("a list filter", json!({"filter": []})),
            ("a string filter", json!({"filter": "x"})),
            ("a string orderBy", json!({"orderBy": "name"})),
            ("a string first", json!({"first": "5"})),
            ("a negative first", json!({"first": -1})),
            ("a fractional first", json!({"first": 2.5})),
            ("an unknown argument", json!({"limit": 5})),
        ];
        for (title, value) in rows {
            let error = extract(&value).expect_err(title);
            assert_eq!(
                *error.code(),
                CommonQueryRunnerExceptionCode::InvalidQueryInput,
                "{title}"
            );
        }
    }

    // ---- own tests -------------------------------------------------------------------------------

    #[test]
    fn messages_and_user_friendly_text() {
        let error = extract(&json!({"filter": "x"})).unwrap_err();
        assert_eq!(
            error.message(),
            "Invalid argument: \"filter\" must be an object"
        );
        assert_eq!(error.user_friendly_message(), STANDARD_ERROR_MESSAGE);
        assert_eq!(
            extract(&json!({"orderBy": 5})).unwrap_err().message(),
            "Invalid argument: \"orderBy\" must be an array"
        );
        assert_eq!(
            extract(&json!({"first": true})).unwrap_err().message(),
            "Invalid argument: \"first\" must be a non-negative integer"
        );
        // the first unknown name in key order wins, even over an invalid known value
        assert_eq!(
            extract(&json!({"first": "bad", "zzz": 1, "aaa": 2}))
                .unwrap_err()
                .message(),
            "Argument not allowed: zzz"
        );
    }

    #[test]
    fn an_undefined_valued_unknown_key_still_counts() {
        let pairs = args(vec![("limit", JsValue::Undefined)]);
        assert_eq!(
            extract_nested_relation_query_args(&pairs)
                .unwrap_err()
                .message(),
            "Argument not allowed: limit"
        );
    }

    #[test]
    fn first_accepts_integral_floats_and_negative_zero_and_rejects_nan_and_infinity() {
        for ok in [1.0, 0.0, -0.0, 1e21] {
            let pairs = args(vec![("first", JsValue::Number(ok))]);
            let first = extract_nested_relation_query_args(&pairs).unwrap().first;
            assert_eq!(first.map(f64::to_bits), Some(ok.to_bits()));
        }
        for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY, -0.5, 2.5, -1.0] {
            let pairs = args(vec![("first", JsValue::Number(bad))]);
            assert!(extract_nested_relation_query_args(&pairs).is_err());
        }
    }

    #[test]
    fn process_order_by_shapes() {
        assert_eq!(process_order_by(JsValue::Undefined), None);
        assert_eq!(process_order_by(JsValue::Null), Some(Value::Null));
        assert_eq!(
            process_order_by(JsValue::from(&json!({"a": 1}))),
            Some(json!([{"a": 1}]))
        );
        assert_eq!(
            process_order_by(JsValue::from(&json!([1]))),
            Some(json!([1]))
        );
        assert_eq!(process_order_by(JsValue::String("x")), Some(json!(["x"])));
    }

    #[test]
    fn golden_nested_relation_query_args() {
        use crate::golden::{self, as_f64_tagged, clean, tag, Outcome};

        let golden = golden::load(include_str!(
            "../../../contract/js-golden/nested-relation-query-args.json"
        ));
        let stats = golden::replay("nested-relation-query-args", &golden, |row| {
            let function = row.function.as_deref().unwrap_or_default();
            // a property or value that is a tagged JS value: undefined stays a present key; the
            // numbers NaN / Infinity / -0 are JsValue::Number; nothing else is tagged here
            let owned: Vec<(String, Option<Value>, Option<f64>, bool)> = match function {
                "extractNestedRelationQueryArgs" => {
                    let Some(Value::Object(map)) = row.input.get("graphqlArguments") else {
                        return Outcome::Unsupported("arguments".into());
                    };
                    map.iter()
                        .map(|(name, value)| match tag(value) {
                            Some("undefined") => (name.clone(), None, None, true),
                            Some(_) => (name.clone(), None, as_f64_tagged(value), false),
                            None => (name.clone(), clean(value).ok().flatten(), None, false),
                        })
                        .collect()
                }
                _ => {
                    let value = row
                        .input
                        .get("orderBy")
                        .cloned()
                        .unwrap_or_else(golden::undefined);
                    match tag(&value) {
                        Some("undefined") => vec![("orderBy".into(), None, None, true)],
                        Some(_) => vec![("orderBy".into(), None, as_f64_tagged(&value), false)],
                        None => vec![("orderBy".into(), clean(&value).ok().flatten(), None, false)],
                    }
                }
            };
            let pairs: Vec<(String, JsValue<'_>)> = owned
                .iter()
                .map(|(name, value, number, undefined)| {
                    let js = if *undefined {
                        JsValue::Undefined
                    } else if let Some(number) = number {
                        JsValue::Number(*number)
                    } else {
                        JsValue::from(value.as_ref())
                    };
                    (name.clone(), js)
                })
                .collect();
            if function == "extractNestedRelationQueryArgs" {
                // JS own-key order: integer-like names first (the input map is in file order)
                match extract_nested_relation_query_args(&pairs) {
                    Ok(extracted) => {
                        let mut out = serde_json::Map::new();
                        if let Some(filter) = extracted.filter {
                            out.insert("filter".into(), filter);
                        }
                        if let Some(order_by) = extracted.order_by {
                            out.insert("orderBy".into(), order_by);
                        }
                        if let Some(first) = extracted.first {
                            out.insert("first".into(), golden::num(first));
                        }
                        Outcome::Output(Value::Object(out))
                    }
                    Err(error) => Outcome::Throws {
                        message: error.message().to_string(),
                        code: Some(error.code().as_str().to_string()),
                        user_friendly_message: Some(error.user_friendly_message().to_string()),
                    },
                }
            } else {
                match process_order_by(pairs[0].1) {
                    Some(value) => Outcome::Output(value),
                    None => Outcome::Output(golden::undefined()),
                }
            }
        });
        assert_eq!(stats.replayed, 291 - stats.not_expressible);
        assert_eq!(stats.not_expressible, 0);
    }
}
