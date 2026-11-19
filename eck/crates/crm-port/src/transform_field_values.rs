//! Q-024 `transform_field_values`: the normalisation applied to a write value after validation.
//!
//! Ports, all under
//! `packages/twenty-server/src/engine/api/common/common-args-processors/data-arg-processor/transformer-utils/`:
//! `transform-text-field.util.ts` -> [`transform_text_field`], `transform-numeric-field.util.ts` ->
//! [`transform_numeric_field`], `transform-raw-json-field.util.ts` -> [`transform_raw_json_field`],
//! `transform-array-field.util.ts` -> [`transform_array_field`], `transform-full-name-field.util.ts` ->
//! [`transform_full_name_field`], `transform-address-field.util.ts` -> [`transform_address_field`],
//! `transform-currency-field.util.ts` -> [`transform_currency_field`], `transform-actor-field.util.ts` ->
//! [`transform_actor_field`].
//!
//! Every function works on any JS value (the TypeScript types are only a promise), so the inputs are
//! [`JsValue`] and the outputs [`JsTree`], which can hold `undefined`, `NaN` and `-0` (a numeric
//! sub-field of `'abc'` becomes `NaN` inside an object). An object result omits a key whose value is
//! `undefined`: upstream keeps the key with the value `undefined`, which `toEqual` and the golden
//! comparison treat as absent, and which `JSON.stringify` drops. Keys come out in the transformer's own
//! order (the object literal of the source), not the input's.
//!
//! Null equivalence is Q-005's: text `null` / `''`, array `null` / `[]`, raw JSON `null` and every
//! object or array without enumerable keys (`isEmptyObject`, shared_basics): a string or number is
//! never an empty object (`typeof 'x' !== 'object'`, @sniptt/guards structural.js:13).
//!
//! JS runtime errors that escape (pinned by golden rows, `TransformError::TypeError`):
//! - a composite transformer called with `undefined` (not `null`) reads `value.<first key>`:
//!   `Cannot read properties of undefined (reading 'firstName')` (the first key read is `source`,
//!   `addressStreet1`, `amountMicros` or `firstName`).
//! - `Number(object)` where the object has an own, non-callable `toString` property (JSON can produce one)
//!   throws `Cannot convert object to primitive value`; the same for an array that holds such an
//!   object (its `join` converts every element).
//!
//! Not covered: `Date` / function / `Map` / bigint inputs (not JSON).

use crate::js::{js_number, JsValue};
use crate::js_inspect::JsTree;
use serde_json::Value;

/// A JS exception that is not one of the application's exception classes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TransformError {
    TypeError(String),
}

impl TransformError {
    pub fn message(&self) -> &str {
        match self {
            TransformError::TypeError(message) => message,
        }
    }
}

/// `isNullEquivalentTextFieldValue(value) ? null : value` (null and `''`).
pub fn transform_text_field(value: JsValue<'_>) -> JsTree {
    match value {
        JsValue::Null | JsValue::String("") => JsTree::Null,
        other => other.to_tree(),
    }
}

/// Does `Number(value)` call a non-callable own `toString`? (`ToPrimitive` tries `valueOf`, which
/// returns the object itself, then `toString`.)
fn has_own_to_string(value: &Value) -> bool {
    match value {
        Value::Object(map) => map.contains_key("toString"),
        // `Array.prototype.join` runs ToString on every element, nested arrays recursively
        Value::Array(items) => items.iter().any(has_own_to_string),
        _ => false,
    }
}

/// `isNull(value) ? null : Number(value)`: `Number(undefined)` is NaN, `Number([])` and `Number('')`
/// are 0, an object is NaN (or a `TypeError`, see the module doc).
pub fn transform_numeric_field(value: JsValue<'_>) -> Result<JsTree, TransformError> {
    let number = match value {
        JsValue::Null => return Ok(JsTree::Null),
        JsValue::Undefined => f64::NAN,
        JsValue::Bool(boolean) => f64::from(u8::from(boolean)),
        JsValue::Number(number) => number,
        JsValue::String(text) => js_number(&Value::String(text.to_string())),
        JsValue::Array(items) => {
            let array = Value::Array(items.to_vec());
            if has_own_to_string(&array) {
                return Err(TransformError::TypeError(
                    "Cannot convert object to primitive value".to_string(),
                ));
            }
            js_number(&array)
        }
        JsValue::Object(map) => {
            let object = Value::Object(map.clone());
            if has_own_to_string(&object) {
                return Err(TransformError::TypeError(
                    "Cannot convert object to primitive value".to_string(),
                ));
            }
            js_number(&object)
        }
    };
    Ok(JsTree::Number(number))
}

/// `isNullEquivalentRawJsonFieldValue(value) ? null : value`.
pub fn transform_raw_json_field(value: JsValue<'_>) -> JsTree {
    let null_equivalent = match value {
        JsValue::Null => true,
        JsValue::Array(items) => items.is_empty(),
        JsValue::Object(map) => map.is_empty(),
        _ => false,
    };
    if null_equivalent {
        JsTree::Null
    } else {
        value.to_tree()
    }
}

/// `isString(value) ? [value] : isNullEquivalentArrayFieldValue(value) ? null : value`.
pub fn transform_array_field(value: JsValue<'_>) -> JsTree {
    match value {
        JsValue::String(text) => JsTree::Array(vec![JsTree::String(text.to_string())]),
        JsValue::Null => JsTree::Null,
        JsValue::Array([]) => JsTree::Null,
        other => other.to_tree(),
    }
}

/// The sub-field value of a composite input as `value.<key>`: `None` is `undefined`. Only an object
/// has such properties (a string, number, boolean or array has none of these names).
fn sub_value<'a>(value: &JsValue<'a>, key: &str) -> Option<&'a Value> {
    match value {
        JsValue::Object(map) => map.get(key),
        _ => None,
    }
}

/// The shared shape of the four composite transformers: `null` gives `null`, `undefined` throws a
/// `TypeError` reading its first key, anything else builds an object from `keys` in order.
fn transform_composite<F>(
    value: JsValue<'_>,
    keys: &[&str],
    mut transform_sub_field: F,
) -> Result<JsTree, TransformError>
where
    F: FnMut(&str, Option<&Value>) -> Result<Option<JsTree>, TransformError>,
{
    match value {
        JsValue::Null => return Ok(JsTree::Null),
        JsValue::Undefined => {
            return Err(TransformError::TypeError(format!(
                "Cannot read properties of undefined (reading '{}')",
                keys.first().copied().unwrap_or_default()
            )))
        }
        _ => {}
    }
    let mut entries = Vec::new();
    for key in keys {
        if let Some(tree) = transform_sub_field(key, sub_value(&value, key))? {
            entries.push(((*key).to_string(), tree));
        }
    }
    Ok(JsTree::Object(entries))
}

/// `isUndefined(v) ? undefined : transformTextField(v)`.
fn text_sub_field(value: Option<&Value>) -> Option<JsTree> {
    value.map(|v| transform_text_field(JsValue::from(v)))
}

/// `isUndefined(v) ? undefined : transformNumericField(v)`.
fn numeric_sub_field(value: Option<&Value>) -> Result<Option<JsTree>, TransformError> {
    value
        .map(|v| transform_numeric_field(JsValue::from(v)))
        .transpose()
}

/// `transformFullNameField`: `firstName` and `lastName` as text.
pub fn transform_full_name_field(value: JsValue<'_>) -> Result<JsTree, TransformError> {
    transform_composite(value, &["firstName", "lastName"], |_, sub| {
        Ok(text_sub_field(sub))
    })
}

/// `transformAddressField`: six text sub-fields, then `addressLat` and `addressLng` as numbers.
pub fn transform_address_field(value: JsValue<'_>) -> Result<JsTree, TransformError> {
    transform_composite(
        value,
        &[
            "addressStreet1",
            "addressStreet2",
            "addressCity",
            "addressState",
            "addressPostcode",
            "addressCountry",
            "addressLat",
            "addressLng",
        ],
        |key, sub| match key {
            "addressLat" | "addressLng" => numeric_sub_field(sub),
            _ => Ok(text_sub_field(sub)),
        },
    )
}

/// `transformCurrencyField`: `amountMicros` as a number, `currencyCode` as text.
pub fn transform_currency_field(value: JsValue<'_>) -> Result<JsTree, TransformError> {
    transform_composite(value, &["amountMicros", "currencyCode"], |key, sub| {
        if key == "amountMicros" {
            numeric_sub_field(sub)
        } else {
            Ok(text_sub_field(sub))
        }
    })
}

/// `transformActorField`: `source` and `workspaceMemberId` are copied untouched, `context` goes through
/// the raw JSON rule and `name` through the text rule (`undefined` stays out).
pub fn transform_actor_field(value: JsValue<'_>) -> Result<JsTree, TransformError> {
    transform_composite(
        value,
        &["source", "context", "name", "workspaceMemberId"],
        |key, sub| {
            Ok(match key {
                "context" => sub.map(|v| transform_raw_json_field(JsValue::from(v))),
                "name" => text_sub_field(sub),
                _ => sub.map(JsTree::from),
            })
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Map};

    /// A JSON value as the tree `toEqual` compares.
    fn tree(value: Value) -> JsTree {
        JsTree::from(&value)
    }

    fn of(value: &Value) -> JsValue<'_> {
        JsValue::from(value)
    }

    /// `expect(result).toEqual(expected)`: object key order is irrelevant.
    fn assert_to_equal(result: JsTree, expected: Value) {
        fn sorted(tree: &JsTree) -> JsTree {
            match tree {
                JsTree::Object(entries) => {
                    let mut entries: Vec<(String, JsTree)> = entries
                        .iter()
                        .map(|(k, v)| (k.clone(), sorted(v)))
                        .collect();
                    entries.sort_by(|a, b| a.0.cmp(&b.0));
                    JsTree::Object(entries)
                }
                JsTree::Array(items) => JsTree::Array(items.iter().map(sorted).collect()),
                other => other.clone(),
            }
        }
        assert_eq!(sorted(&result), sorted(&tree(expected)));
    }

    // ---- transform-text-field.util.spec.ts: 3 cases ----------------------------------------------

    #[test]
    fn text_returns_null_when_value_is_null() {
        assert_eq!(transform_text_field(JsValue::Null), JsTree::Null);
    }
    #[test]
    fn text_returns_null_when_value_is_empty_string() {
        assert_eq!(transform_text_field(JsValue::String("")), JsTree::Null);
    }
    #[test]
    fn text_returns_the_string_when_value_is_a_non_empty_string() {
        assert_eq!(
            transform_text_field(JsValue::String("hello world")),
            JsTree::String("hello world".into())
        );
    }

    // ---- transform-numeric-field.util.spec.ts: 3 cases -------------------------------------------

    #[test]
    fn numeric_returns_null_when_value_is_null() {
        assert_eq!(
            transform_numeric_field(JsValue::Null).unwrap(),
            JsTree::Null
        );
    }
    // the literal is the spec's own (3.14159), which clippy takes for PI
    #[allow(clippy::approx_constant)]
    #[test]
    fn numeric_returns_the_number_when_value_is_a_float() {
        assert_eq!(
            transform_numeric_field(JsValue::Number(3.14159)).unwrap(),
            JsTree::Number(3.14159)
        );
    }
    #[test]
    fn numeric_transforms_a_numeric_string_with_decimals() {
        assert_eq!(
            transform_numeric_field(JsValue::String("123.456")).unwrap(),
            JsTree::Number(123.456)
        );
    }

    // ---- transform-raw-json-field.util.spec.ts: 3 cases ------------------------------------------

    #[test]
    fn raw_json_returns_null_when_value_is_null() {
        assert_eq!(transform_raw_json_field(JsValue::Null), JsTree::Null);
    }
    #[test]
    fn raw_json_returns_null_when_value_is_an_empty_object() {
        assert_eq!(transform_raw_json_field(of(&json!({}))), JsTree::Null);
    }
    #[test]
    fn raw_json_returns_null_when_value_is_an_empty_array() {
        // the upstream title says "the string"; the assertion is toBeNull
        assert_eq!(transform_raw_json_field(of(&json!([]))), JsTree::Null);
    }

    // ---- transform-array-field.util.spec.ts: 4 cases ---------------------------------------------

    #[test]
    fn array_returns_null_when_value_is_null() {
        assert_eq!(transform_array_field(JsValue::Null), JsTree::Null);
    }
    #[test]
    fn array_returns_null_when_value_is_an_empty_array() {
        assert_eq!(transform_array_field(of(&json!([]))), JsTree::Null);
    }
    #[test]
    fn array_returns_an_array_when_value_is_a_string() {
        assert_eq!(
            transform_array_field(JsValue::String("singleString")),
            tree(json!(["singleString"]))
        );
    }
    #[test]
    fn array_returns_the_array_when_value_is_an_array_of_strings() {
        assert_eq!(
            transform_array_field(of(&json!(["string1", "string2", "string3"]))),
            tree(json!(["string1", "string2", "string3"]))
        );
    }

    // ---- transform-full-name-field.util.spec.ts: 3 cases -----------------------------------------

    #[test]
    fn full_name_returns_null_when_value_is_null() {
        assert_eq!(
            transform_full_name_field(JsValue::Null).unwrap(),
            JsTree::Null
        );
    }
    #[test]
    fn full_name_both_fields() {
        assert_to_equal(
            transform_full_name_field(of(&json!({"firstName": "John", "lastName": "Doe"})))
                .unwrap(),
            json!({"firstName": "John", "lastName": "Doe"}),
        );
    }
    #[test]
    fn full_name_only_last_name_empty_becomes_null() {
        let result = transform_full_name_field(of(&json!({"lastName": ""}))).unwrap();
        assert_to_equal(result.clone(), json!({"lastName": null}));
        // and `firstName` is left out, not null
        assert!(matches!(&result, JsTree::Object(entries) if entries.len() == 1));
    }

    // ---- transform-address-field.util.spec.ts: 4 cases -------------------------------------------

    #[test]
    fn address_returns_null_when_value_is_null() {
        assert_eq!(
            transform_address_field(JsValue::Null).unwrap(),
            JsTree::Null
        );
    }
    #[test]
    fn address_returns_an_empty_object_for_an_empty_object() {
        assert_to_equal(transform_address_field(of(&json!({}))).unwrap(), json!({}));
    }
    #[test]
    fn address_preserves_undefined_for_fields_that_are_not_provided() {
        assert_to_equal(
            transform_address_field(of(
                &json!({"addressStreet1": "123 Main St", "addressCity": "San Francisco"}),
            ))
            .unwrap(),
            json!({"addressStreet1": "123 Main St", "addressCity": "San Francisco"}),
        );
    }
    #[test]
    fn address_handles_mixed_null_undefined_and_valid_values() {
        let input = json!({"addressStreet1": "123 Main St", "addressStreet2": null, "addressCity": "San Francisco",
                           "addressLat": 37.7749, "addressLng": null});
        assert_to_equal(transform_address_field(of(&input)).unwrap(), input.clone());
    }

    // ---- transform-currency-field.util.spec.ts: 8 cases ------------------------------------------

    #[test]
    fn currency_returns_null_when_value_is_null() {
        assert_eq!(
            transform_currency_field(JsValue::Null).unwrap(),
            JsTree::Null
        );
    }
    #[test]
    fn currency_returns_an_empty_object_for_an_empty_object() {
        assert_to_equal(transform_currency_field(of(&json!({}))).unwrap(), json!({}));
    }
    #[test]
    fn currency_amount_micros_from_number() {
        assert_to_equal(
            transform_currency_field(of(&json!({"amountMicros": 1000}))).unwrap(),
            json!({"amountMicros": 1000}),
        );
    }
    #[test]
    fn currency_amount_micros_from_string_to_number() {
        assert_to_equal(
            transform_currency_field(of(&json!({"amountMicros": "1000"}))).unwrap(),
            json!({"amountMicros": 1000}),
        );
    }
    #[test]
    fn currency_currency_code() {
        assert_to_equal(
            transform_currency_field(of(&json!({"currencyCode": "USD"}))).unwrap(),
            json!({"currencyCode": "USD"}),
        );
    }
    #[test]
    fn currency_both_fields() {
        assert_to_equal(
            transform_currency_field(of(&json!({"amountMicros": "2500", "currencyCode": "EUR"})))
                .unwrap(),
            json!({"amountMicros": 2500, "currencyCode": "EUR"}),
        );
    }
    #[test]
    fn currency_null_amount_micros() {
        assert_to_equal(
            transform_currency_field(of(&json!({"amountMicros": null}))).unwrap(),
            json!({"amountMicros": null}),
        );
    }
    #[test]
    fn currency_null_currency_code() {
        assert_to_equal(
            transform_currency_field(of(&json!({"currencyCode": null}))).unwrap(),
            json!({"currencyCode": null}),
        );
    }

    // ---- transform-actor-field.util.spec.ts: 6 cases ---------------------------------------------

    #[test]
    fn actor_returns_null_when_value_is_null() {
        assert_eq!(transform_actor_field(JsValue::Null).unwrap(), JsTree::Null);
    }
    #[test]
    fn actor_with_source_only() {
        assert_to_equal(
            transform_actor_field(of(&json!({"source": "EMAIL"}))).unwrap(),
            json!({"source": "EMAIL"}),
        );
    }
    #[test]
    fn actor_with_source_and_context() {
        let input =
            json!({"source": "WORKFLOW", "context": {"workflowId": "123", "stepId": "step-1"}});
        assert_to_equal(transform_actor_field(of(&input)).unwrap(), input.clone());
    }
    #[test]
    fn actor_with_null_source() {
        let input = json!({"source": null, "context": {"userId": "456"}});
        assert_to_equal(transform_actor_field(of(&input)).unwrap(), input.clone());
    }
    #[test]
    fn actor_with_null_context() {
        let input = json!({"source": "API", "context": null});
        assert_to_equal(transform_actor_field(of(&input)).unwrap(), input.clone());
    }
    #[test]
    fn actor_empty_context_object_becomes_null() {
        assert_to_equal(
            transform_actor_field(of(&json!({"source": "EMAIL", "context": {}}))).unwrap(),
            json!({"source": "EMAIL", "context": null}),
        );
    }

    // ---- own tests -------------------------------------------------------------------------------

    #[test]
    fn composites_called_with_undefined_throw_a_type_error() {
        assert_eq!(
            transform_full_name_field(JsValue::Undefined)
                .unwrap_err()
                .message(),
            "Cannot read properties of undefined (reading 'firstName')"
        );
        assert_eq!(
            transform_actor_field(JsValue::Undefined)
                .unwrap_err()
                .message(),
            "Cannot read properties of undefined (reading 'source')"
        );
    }

    #[test]
    fn numeric_sub_field_of_text_is_nan_and_object_with_own_to_string_throws() {
        let result = transform_currency_field(of(&json!({"amountMicros": "abc"}))).unwrap();
        assert!(matches!(&result, JsTree::Object(entries)
            if matches!(entries.first(), Some((k, JsTree::Number(n))) if k == "amountMicros" && n.is_nan())));
        assert_eq!(
            transform_numeric_field(of(&json!({"toString": "x"})))
                .unwrap_err()
                .message(),
            "Cannot convert object to primitive value"
        );
        assert_eq!(
            transform_numeric_field(of(&json!([{"toString": 1}])))
                .unwrap_err()
                .message(),
            "Cannot convert object to primitive value"
        );
    }

    #[test]
    fn output_follows_the_transformers_own_key_order() {
        let result =
            transform_full_name_field(of(&json!({"lastName": "b", "firstName": "a"}))).unwrap();
        assert_eq!(
            result,
            JsTree::Object(vec![
                ("firstName".into(), JsTree::String("a".into())),
                ("lastName".into(), JsTree::String("b".into())),
            ])
        );
    }

    /// The golden file's tagged form of a result tree.
    fn tagged(tree: &JsTree) -> Value {
        match tree {
            JsTree::Undefined => crate::golden::undefined(),
            JsTree::Null => Value::Null,
            JsTree::Bool(b) => Value::Bool(*b),
            JsTree::Number(n) => crate::golden::num(*n),
            JsTree::String(s) => Value::String(s.clone()),
            JsTree::Array(items) => Value::Array(items.iter().map(tagged).collect()),
            JsTree::Object(entries) => Value::Object(
                entries
                    .iter()
                    .map(|(k, v)| (k.clone(), tagged(v)))
                    .collect::<Map<String, Value>>(),
            ),
        }
    }

    #[test]
    fn golden_transform_field_values() {
        use crate::golden::{self, clean, js_value_of, tag, Outcome};

        let golden = golden::load(include_str!(
            "../../../contract/js-golden/transform-field-values.json"
        ));
        let stats = golden::replay("transform-field-values", &golden, |row| {
            let raw = row
                .input
                .get("value")
                .cloned()
                .unwrap_or_else(golden::undefined);
            let holder = if tag(&raw).is_some() {
                None
            } else {
                match clean(&raw) {
                    Ok(cleaned) => cleaned,
                    Err(why) => return Outcome::Unsupported(why),
                }
            };
            let value = match js_value_of(&raw, &holder) {
                Ok(value) => value,
                Err(why) => return Outcome::Unsupported(why),
            };
            let result: Result<JsTree, TransformError> =
                match row.function.as_deref().unwrap_or_default() {
                    "transformTextField" => Ok(transform_text_field(value)),
                    "transformNumericField" => transform_numeric_field(value),
                    "transformRawJsonField" => Ok(transform_raw_json_field(value)),
                    "transformArrayField" => Ok(transform_array_field(value)),
                    "transformFullNameField" => transform_full_name_field(value),
                    "transformAddressField" => transform_address_field(value),
                    "transformCurrencyField" => transform_currency_field(value),
                    "transformActorField" => transform_actor_field(value),
                    other => return Outcome::Unsupported(format!("function {other:?}")),
                };
            match result {
                Ok(tree) => Outcome::Output(tagged(&tree)),
                Err(error) => Outcome::Throws {
                    message: error.message().to_string(),
                    code: None,
                    user_friendly_message: None,
                },
            }
        });
        assert_eq!(stats.replayed, GOLDEN_ROWS - GOLDEN_NOT_EXPRESSIBLE);
        assert_eq!(stats.not_expressible, GOLDEN_NOT_EXPRESSIBLE);
    }

    const GOLDEN_ROWS: usize = 867;
    const GOLDEN_NOT_EXPRESSIBLE: usize = 4;
}
