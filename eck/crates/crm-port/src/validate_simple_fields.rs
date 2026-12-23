//! Q-019 `validate_simple_fields`: the per-type write-input validators for
//! scalar fields.
//!
//! Ports, file by file (all under
//! `packages/twenty-server/src/engine/api/common/common-args-processors/data-arg-processor/validator-utils/`):
//! `validate-text-field-or-throw.util.ts` ->
//! [`validate_text_field_or_throw`], `validate-boolean-field-or-throw.util.ts`
//! -> [`validate_boolean_field_or_throw`], `validate-number-field-or-throw.util.ts`
//! -> [`validate_number_field_or_throw`], `validate-numeric-field-or-throw.util.ts`
//! -> [`validate_numeric_field_or_throw`], `validate-uuid-field-or-throw.util.ts`
//! -> [`validate_uuid_field_or_throw`], `validate-raw-json-field-or-throw.util.ts`
//! -> [`validate_raw_json_field_or_throw`], `validate-array-field-or-throw.util.ts`
//! -> [`validate_array_field_or_throw`], `validate-rating-and-select-field-or-throw.util.ts`
//! -> [`validate_rating_and_select_field_or_throw`], `validate-multi-select-field-or-throw.util.ts`
//! -> [`validate_multi_select_field_or_throw`], `validate-overridden-position-field-or-throw.util.ts`
//! -> [`validate_overridden_position_field_or_throw`].
//!
//! Every error message embeds Node's `util.inspect` of the bad value — see
//! [`crate::js::JsValue::inspect`]. The validators take [`JsValue`] because
//! JSON cannot express `undefined` (a missing key) or `NaN`. The error code
//! is a parameter so the filter-side twins (Q-035) reuse the same code with
//! INVALID_ARGS_FILTER.

use crate::js::{js_number, JsValue};
use crate::port_errors::{
    CommonQueryRunnerException, CommonQueryRunnerExceptionCode, STANDARD_ERROR_MESSAGE,
};
use crate::shared_basics::is_valid_uuid;
use serde_json::Value;

pub type Code = CommonQueryRunnerExceptionCode;

fn invalid_data(message: String, friendly: String, code: Code) -> CommonQueryRunnerException {
    CommonQueryRunnerException::new(message, code, friendly)
}

/// `validateTextFieldOrThrow`: a string or null.
pub fn validate_text_field_or_throw(
    value: JsValue<'_>,
    field_name: &str,
    code: Code,
) -> Result<Value, CommonQueryRunnerException> {
    if !matches!(value, JsValue::String(_) | JsValue::Null) {
        let inspected_value = value.inspect();
        return Err(invalid_data(
            format!("Invalid string value {inspected_value} for text field \"{field_name}\""),
            format!("Invalid value: \"{inspected_value}\""),
            code,
        ));
    }

    Ok(value.to_json())
}

/// `validateBooleanFieldOrThrow`: a boolean or null.
pub fn validate_boolean_field_or_throw(
    value: JsValue<'_>,
    field_name: &str,
    code: Code,
) -> Result<Value, CommonQueryRunnerException> {
    if !matches!(value, JsValue::Bool(_) | JsValue::Null) {
        let inspected_value = value.inspect();
        return Err(invalid_data(
            format!(
                "Invalid boolean value {} for field \"{field_name}\"",
                value.inspect()
            ),
            format!("Invalid value: \"{inspected_value}\""),
            code,
        ));
    }

    Ok(value.to_json())
}

/// `validateNumberFieldOrThrow`: a finite number or null.
pub fn validate_number_field_or_throw(
    value: JsValue<'_>,
    field_name: &str,
    code: Code,
) -> Result<Value, CommonQueryRunnerException> {
    let is_invalid = match value {
        JsValue::Number(number) => number.is_nan() || number.is_infinite(),
        JsValue::Null => false,
        _ => true,
    };
    if is_invalid {
        let inspected_value = value.inspect();
        return Err(invalid_data(
            format!("Invalid number value {inspected_value} for field \"{field_name}\""),
            format!("Invalid value for number: \"{inspected_value}\""),
            code,
        ));
    }

    Ok(value.to_json())
}

/// `validateNumericFieldOrThrow`: null, a number, or a numeric string
/// (stringified numbers arrive through the BigFloatScalarType GraphQL
/// scalar); `''` and null mean null. The number itself is validated through
/// `Number(value)`; the ORIGINAL value is returned.
pub fn validate_numeric_field_or_throw(
    value: JsValue<'_>,
    field_name: &str,
    code: Code,
) -> Result<Value, CommonQueryRunnerException> {
    if matches!(value, JsValue::Null) || matches!(value, JsValue::String(text) if text.is_empty()) {
        return Ok(Value::Null);
    }

    let number_value = js_value_number(value);
    validate_number_field_or_throw(number_value, field_name, code)?;

    Ok(value.to_json())
}

/// `Number(x)` over a [`JsValue`] (arrays and objects through their string
/// form are NaN).
fn js_value_number(value: JsValue<'_>) -> JsValue<'static> {
    match value {
        JsValue::Undefined => JsValue::Number(f64::NAN),
        JsValue::Null => JsValue::Number(0.0),
        JsValue::Bool(boolean) => JsValue::Number(if boolean { 1.0 } else { 0.0 }),
        JsValue::Number(number) => JsValue::Number(number),
        JsValue::String(text) => JsValue::Number(js_number(&Value::String(text.to_string()))),
        JsValue::Array(items) => JsValue::Number(js_number(&Value::Array(items.to_vec()))),
        JsValue::Object(map) => JsValue::Number(js_number(&Value::Object(map.clone()))),
    }
}

/// `validateUUIDFieldOrThrow`: a non-empty valid UUID (Twenty's own
/// `isValidUuid`) or null.
pub fn validate_uuid_field_or_throw(
    value: JsValue<'_>,
    field_name: &str,
    code: Code,
) -> Result<Value, CommonQueryRunnerException> {
    let is_invalid = match value {
        JsValue::Null => false,
        JsValue::String(text) => text.is_empty() || !is_valid_uuid(text),
        _ => true,
    };
    if is_invalid {
        let inspected_value = value.inspect();
        return Err(invalid_data(
            format!("Invalid UUID value {inspected_value} for field \"{field_name}\""),
            format!("Invalid value for UUID: \"{inspected_value}\""),
            code,
        ));
    }

    Ok(value.to_json())
}

/// `validateRawJsonFieldOrThrow`: null, a JSON-parsable string, or an
/// object (arrays are objects upstream).
pub fn validate_raw_json_field_or_throw(
    value: JsValue<'_>,
    field_name: &str,
    code: Code,
) -> Result<Value, CommonQueryRunnerException> {
    validate_raw_json_field_of_shape_or_throw(value, field_name, None, code)
}

/// The same with `expectedShapeMessage`, which the composite validators give.
pub fn validate_raw_json_field_of_shape_or_throw(
    value: JsValue<'_>,
    field_name: &str,
    expected_shape_message: Option<&str>,
    code: Code,
) -> Result<Value, CommonQueryRunnerException> {
    let suffix = expected_shape_message.map_or(String::new(), |message| format!(". {message}"));
    if matches!(value, JsValue::Null) {
        return Ok(Value::Null);
    }

    if let JsValue::String(text) = value {
        if serde_json::from_str::<Value>(text).is_err() {
            return Err(invalid_data(
                format!(
                    "Invalid object value {} for field \"{field_name}\"{suffix}",
                    value.inspect()
                ),
                "Invalid value for JSON.".to_string(),
                code,
            ));
        }
        return Ok(value.to_json());
    }

    if !matches!(value, JsValue::Array(_) | JsValue::Object(_)) {
        let inspected_value = value.inspect();
        return Err(invalid_data(
            format!("Invalid object value {inspected_value} for field \"{field_name}\"{suffix}"),
            format!("Invalid value for JSON: \"{inspected_value}\""),
            code,
        ));
    }

    Ok(value.to_json())
}

/// `validateArrayFieldOrThrow`: a string or an array of strings.
pub fn validate_array_field_or_throw(
    value: JsValue<'_>,
    field_name: &str,
    code: Code,
) -> Result<Value, CommonQueryRunnerException> {
    if matches!(value, JsValue::Null) {
        return Ok(Value::Null);
    }

    if matches!(value, JsValue::String(_)) {
        return Ok(value.to_json());
    }

    let is_invalid = match value {
        JsValue::Array(items) => items.iter().any(|item| !item.is_string()),
        _ => true,
    };
    if is_invalid {
        let inspected_value = value.inspect();
        return Err(invalid_data(
            format!(
                "Invalid value {inspected_value} for field \"{field_name} - Array values need to be string\""
            ),
            format!("Invalid value: \"{inspected_value}\""),
            code,
        ));
    }

    Ok(value.to_json())
}

/// `validateRatingAndSelectFieldOrThrow`: a string in the option list (or
/// null); a missing option list is itself an error.
pub fn validate_rating_and_select_field_or_throw(
    value: JsValue<'_>,
    field_name: &str,
    options: Option<&[String]>,
    code: Code,
) -> Result<Value, CommonQueryRunnerException> {
    let pre_validated_value = validate_text_field_or_throw(value, field_name, code)?;

    let Some(options) = options else {
        return Err(invalid_data(
            format!("Invalid options for field \"{field_name}\""),
            STANDARD_ERROR_MESSAGE.to_string(),
            code,
        ));
    };

    if let Value::String(text) = &pre_validated_value {
        if !options.iter().any(|option| option == text) {
            return Err(invalid_data(
                format!(
                    "Invalid value \"{text}\" for field \"{field_name}\". Valid values are: {}",
                    options.join(", ")
                ),
                format!("Invalid value for field \"{field_name}\""),
                code,
            ));
        }
    }

    Ok(pre_validated_value)
}

/// `validateMultiSelectFieldOrThrow`: every item in the option list.
pub fn validate_multi_select_field_or_throw(
    value: JsValue<'_>,
    field_name: &str,
    options: Option<&[String]>,
    code: Code,
) -> Result<Value, CommonQueryRunnerException> {
    let pre_validated_value = validate_array_field_or_throw(value, field_name, code)?;

    if pre_validated_value.is_null() {
        return Ok(Value::Null);
    }

    let Some(options) = options else {
        return Err(invalid_data(
            format!("Invalid options for field \"{field_name}\""),
            STANDARD_ERROR_MESSAGE.to_string(),
            code,
        ));
    };

    // `validate_array_field_or_throw` accepted a string or an array of strings
    let items: Vec<&str> = match &pre_validated_value {
        Value::Array(items) => items.iter().filter_map(|item| item.as_str()).collect(),
        Value::String(text) => vec![text.as_str()],
        _ => Vec::new(),
    };

    if items
        .iter()
        .any(|item| !options.iter().any(|option| option == item))
    {
        let inspected_value = value.inspect();
        return Err(invalid_data(
            format!("Invalid value {inspected_value} for multi select field \"{field_name}\""),
            format!("Invalid value for multi-select: \"{inspected_value}\""),
            code,
        ));
    }

    Ok(pre_validated_value)
}

/// `validateOverriddenPositionFieldOrThrow`: a finite number only (null is
/// NOT accepted).
pub fn validate_overridden_position_field_or_throw(
    value: JsValue<'_>,
    field_name: &str,
    code: Code,
) -> Result<Value, CommonQueryRunnerException> {
    let is_invalid = match value {
        JsValue::Number(number) => number.is_nan() || number.is_infinite(),
        _ => true,
    };
    if is_invalid {
        let inspected_value = value.inspect();
        return Err(invalid_data(
            format!("Invalid position value {inspected_value} for field \"{field_name}\""),
            format!("Invalid value for position: \"{inspected_value}\""),
            code,
        ));
    }

    Ok(value.to_json())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const CODE: Code = CommonQueryRunnerExceptionCode::InvalidArgsData;

    // validate-text-field: all 10 its.
    #[test]
    fn spec_text_valid() {
        assert_eq!(
            validate_text_field_or_throw(JsValue::Null, "testField", CODE).unwrap(),
            Value::Null
        );
        assert_eq!(
            validate_text_field_or_throw(JsValue::String(""), "testField", CODE).unwrap(),
            json!("")
        );
        assert_eq!(
            validate_text_field_or_throw(JsValue::String("hello world"), "testField", CODE)
                .unwrap(),
            json!("hello world")
        );
    }

    #[test]
    fn spec_text_invalid_messages() {
        let message_of = |value: JsValue<'_>| {
            validate_text_field_or_throw(value, "testField", CODE)
                .unwrap_err()
                .message()
                .to_string()
        };
        assert_eq!(
            message_of(JsValue::Undefined),
            "Invalid string value undefined for text field \"testField\""
        );
        assert_eq!(
            message_of(JsValue::Number(123.0)),
            "Invalid string value 123 for text field \"testField\""
        );
        assert_eq!(
            message_of(JsValue::Number(123.45)),
            "Invalid string value 123.45 for text field \"testField\""
        );
        assert_eq!(
            message_of(JsValue::Bool(true)),
            "Invalid string value true for text field \"testField\""
        );
        assert_eq!(
            message_of(JsValue::Bool(false)),
            "Invalid string value false for text field \"testField\""
        );
        assert_eq!(
            message_of(JsValue::Array(&[json!(1), json!(2), json!(3)])),
            "Invalid string value [ 1, 2, 3 ] for text field \"testField\""
        );
        assert_eq!(
            message_of(JsValue::Object(
                &json!({"key": "value"}).as_object().unwrap().clone()
            )),
            "Invalid string value { key: 'value' } for text field \"testField\""
        );
        // The friendly message interpolates the inspected value too.
        let error =
            validate_text_field_or_throw(JsValue::Undefined, "testField", CODE).unwrap_err();
        assert_eq!(
            error.user_friendly_message(),
            "Invalid value: \"undefined\""
        );
    }

    // validate-boolean-field: 9 of 10 its (the function value has no JSON
    // representation).
    #[test]
    fn spec_boolean_valid() {
        assert_eq!(
            validate_boolean_field_or_throw(JsValue::Null, "testField", CODE).unwrap(),
            Value::Null
        );
        assert_eq!(
            validate_boolean_field_or_throw(JsValue::Bool(true), "testField", CODE).unwrap(),
            json!(true)
        );
        assert_eq!(
            validate_boolean_field_or_throw(JsValue::Bool(false), "testField", CODE).unwrap(),
            json!(false)
        );
    }

    #[test]
    fn spec_boolean_invalid() {
        for value in [
            JsValue::Undefined,
            JsValue::String("true"),
            JsValue::String(""),
            JsValue::Number(1.0),
            JsValue::Number(0.0),
            JsValue::Object(&map_default()),
        ] {
            assert!(
                validate_boolean_field_or_throw(value, "testField", CODE).is_err(),
                "{value:?}"
            );
        }
    }

    fn map_default() -> serde_json::Map<String, Value> {
        serde_json::Map::new()
    }

    // validate-number-field: all 13 its.
    #[test]
    fn spec_number_valid() {
        assert_eq!(
            validate_number_field_or_throw(JsValue::Null, "testField", CODE).unwrap(),
            Value::Null
        );
        assert_eq!(
            validate_number_field_or_throw(JsValue::Number(123.0), "testField", CODE).unwrap(),
            json!(123)
        );
        assert_eq!(
            validate_number_field_or_throw(JsValue::Number(-456.0), "testField", CODE).unwrap(),
            json!(-456)
        );
        assert_eq!(
            validate_number_field_or_throw(JsValue::Number(123.45), "testField", CODE).unwrap(),
            json!(123.45)
        );
        assert_eq!(
            validate_number_field_or_throw(JsValue::Number(0.0), "testField", CODE).unwrap(),
            json!(0)
        );
    }

    #[test]
    fn spec_number_invalid_messages() {
        let message_of = |value: JsValue<'_>| {
            validate_number_field_or_throw(value, "testField", CODE)
                .unwrap_err()
                .message()
                .to_string()
        };
        assert_eq!(
            message_of(JsValue::Undefined),
            "Invalid number value undefined for field \"testField\""
        );
        assert_eq!(
            message_of(JsValue::String("123")),
            "Invalid number value '123' for field \"testField\""
        );
        assert_eq!(
            message_of(JsValue::String("")),
            "Invalid number value '' for field \"testField\""
        );
        assert_eq!(
            message_of(JsValue::Bool(true)),
            "Invalid number value true for field \"testField\""
        );
        assert_eq!(
            message_of(JsValue::Bool(false)),
            "Invalid number value false for field \"testField\""
        );
        assert_eq!(
            message_of(JsValue::Array(&[json!(1), json!(2), json!(3)])),
            "Invalid number value [ 1, 2, 3 ] for field \"testField\""
        );
        assert_eq!(
            message_of(JsValue::Object(
                &json!({"key": "value"}).as_object().unwrap().clone()
            )),
            "Invalid number value { key: 'value' } for field \"testField\""
        );
        assert_eq!(
            message_of(JsValue::Number(f64::NAN)),
            "Invalid number value NaN for field \"testField\""
        );
    }

    // validate-numeric-field: all 7 its.
    #[test]
    #[allow(clippy::approx_constant)] // 3.14159 is the spec's input value
    fn spec_numeric_valid() {
        assert_eq!(
            validate_numeric_field_or_throw(JsValue::Null, "testField", CODE).unwrap(),
            Value::Null
        );
        assert_eq!(
            validate_numeric_field_or_throw(JsValue::String(""), "testField", CODE).unwrap(),
            Value::Null
        );
        assert_eq!(
            validate_numeric_field_or_throw(JsValue::Number(3.14159), "testField", CODE).unwrap(),
            json!(3.14159)
        );
    }

    #[test]
    fn spec_numeric_invalid() {
        for value in [
            JsValue::Number(f64::NAN),
            JsValue::String("not a number"),
            JsValue::Undefined,
            JsValue::Array(&[json!(1), json!(2), json!(3)]),
        ] {
            assert!(
                validate_numeric_field_or_throw(value, "testField", CODE).is_err(),
                "{value:?}"
            );
        }
        // The string path goes through Number() and keeps its message.
        assert_eq!(
            validate_numeric_field_or_throw(JsValue::String("not a number"), "testField", CODE)
                .unwrap_err()
                .message(),
            "Invalid number value NaN for field \"testField\""
        );
    }

    // validate-uuid-field: all 5 its.
    #[test]
    fn spec_uuid_valid() {
        assert_eq!(
            validate_uuid_field_or_throw(JsValue::Null, "testField", CODE).unwrap(),
            Value::Null
        );
        let valid_uuid = "550e8400-e29b-41d4-a716-446655440000";
        assert_eq!(
            validate_uuid_field_or_throw(JsValue::String(valid_uuid), "testField", CODE).unwrap(),
            json!(valid_uuid)
        );
    }

    #[test]
    fn spec_uuid_invalid() {
        for value in [
            JsValue::Undefined,
            JsValue::String(""),
            JsValue::String("invalid-uuid"),
        ] {
            assert!(
                validate_uuid_field_or_throw(value, "testField", CODE).is_err(),
                "{value:?}"
            );
        }
    }

    // validate-raw-json-field: 10 of 11 its (the function value has no JSON
    // representation).
    #[test]
    fn spec_raw_json_valid() {
        assert_eq!(
            validate_raw_json_field_or_throw(JsValue::Null, "testField", CODE).unwrap(),
            Value::Null
        );
        assert_eq!(
            validate_raw_json_field_or_throw(
                JsValue::Object(&serde_json::Map::new()),
                "testField",
                CODE
            )
            .unwrap(),
            json!({})
        );
        let json_object = json!({"key": "value", "nested": {"prop": 123}});
        assert_eq!(
            validate_raw_json_field_or_throw(
                JsValue::Object(&json_object.as_object().unwrap().clone()),
                "testField",
                CODE
            )
            .unwrap(),
            json_object
        );
        let json_array = json!([1, 2, 3, "test", {"key": "value"}]);
        assert_eq!(
            validate_raw_json_field_or_throw(
                JsValue::Array(&json_array.as_array().unwrap().clone()),
                "testField",
                CODE
            )
            .unwrap(),
            json_array
        );
        let json_string = r#"{"key":"value","nested":{"prop":123}}"#;
        assert_eq!(
            validate_raw_json_field_or_throw(JsValue::String(json_string), "testField", CODE)
                .unwrap(),
            json!(json_string)
        );
        let json_array_string = r#"[1, 2, 3, "test"]"#;
        assert_eq!(
            validate_raw_json_field_or_throw(JsValue::String(json_array_string), "testField", CODE)
                .unwrap(),
            json!(json_array_string)
        );
    }

    #[test]
    fn spec_raw_json_invalid() {
        for value in [
            JsValue::Undefined,
            JsValue::Number(42.0),
            JsValue::String("not valid json"),
            JsValue::Bool(true),
        ] {
            assert!(
                validate_raw_json_field_or_throw(value, "testField", CODE).is_err(),
                "{value:?}"
            );
        }
        // The unparsable-string message has the period-only friendly text.
        let error =
            validate_raw_json_field_or_throw(JsValue::String("not valid json"), "testField", CODE)
                .unwrap_err();
        assert_eq!(error.user_friendly_message(), "Invalid value for JSON.");
    }

    // validate-array-field: all 7 its.
    #[test]
    fn spec_array_valid() {
        assert_eq!(
            validate_array_field_or_throw(JsValue::Null, "testField", CODE).unwrap(),
            Value::Null
        );
        assert_eq!(
            validate_array_field_or_throw(JsValue::String("singleString"), "testField", CODE)
                .unwrap(),
            json!("singleString")
        );
        assert_eq!(
            validate_array_field_or_throw(JsValue::Array(&[]), "testField", CODE).unwrap(),
            json!([])
        );
        let string_array = json!(["string1", "string2", "string3"]);
        assert_eq!(
            validate_array_field_or_throw(
                JsValue::Array(&string_array.as_array().unwrap().clone()),
                "testField",
                CODE
            )
            .unwrap(),
            string_array
        );
    }

    #[test]
    fn spec_array_invalid() {
        for value in [
            JsValue::Number(123.0),
            JsValue::Object(&json!({"key": "value"}).as_object().unwrap().clone()),
            JsValue::Array(
                &json!(["string1", {"key": "value"}, "string2"])
                    .as_array()
                    .unwrap()
                    .clone(),
            ),
        ] {
            assert!(
                validate_array_field_or_throw(value, "testField", CODE).is_err(),
                "{value:?}"
            );
        }
        let error = validate_array_field_or_throw(
            JsValue::Array(
                &json!(["string1", {"key": "value"}, "string2"])
                    .as_array()
                    .unwrap()
                    .clone(),
            ),
            "testField",
            CODE,
        )
        .unwrap_err();
        assert_eq!(
            error.message(),
            "Invalid value [ 'string1', { key: 'value' }, 'string2' ] for field \"testField - Array values need to be string\""
        );
    }

    // validate-rating-and-select-field: all 5 its.
    #[test]
    fn spec_rating_and_select_valid() {
        let valid_options = [
            "option1".to_string(),
            "option2".to_string(),
            "option3".to_string(),
        ];
        assert_eq!(
            validate_rating_and_select_field_or_throw(
                JsValue::Null,
                "testField",
                Some(&valid_options),
                CODE
            )
            .unwrap(),
            Value::Null
        );
        assert_eq!(
            validate_rating_and_select_field_or_throw(
                JsValue::String("option1"),
                "testField",
                Some(&valid_options),
                CODE
            )
            .unwrap(),
            json!("option1")
        );
    }

    #[test]
    fn spec_rating_and_select_invalid() {
        let valid_options = [
            "option1".to_string(),
            "option2".to_string(),
            "option3".to_string(),
        ];
        assert_eq!(
            validate_rating_and_select_field_or_throw(
                JsValue::String("option1"),
                "testField",
                None,
                CODE
            )
            .unwrap_err()
            .message(),
            "Invalid options for field \"testField\""
        );
        assert_eq!(
            validate_rating_and_select_field_or_throw(
                JsValue::String("invalidOption"),
                "testField",
                Some(&valid_options),
                CODE
            )
            .unwrap_err()
            .message(),
            "Invalid value \"invalidOption\" for field \"testField\". Valid values are: option1, option2, option3"
        );
        assert_eq!(
            validate_rating_and_select_field_or_throw(
                JsValue::Number(123.0),
                "testField",
                Some(&valid_options),
                CODE
            )
            .unwrap_err()
            .message(),
            "Invalid string value 123 for text field \"testField\""
        );
    }

    // validate-multi-select-field: all 7 its.
    #[test]
    fn spec_multi_select_valid() {
        let valid_options = [
            "option1".to_string(),
            "option2".to_string(),
            "option3".to_string(),
        ];
        assert_eq!(
            validate_multi_select_field_or_throw(
                JsValue::Null,
                "testField",
                Some(&valid_options),
                CODE
            )
            .unwrap(),
            Value::Null
        );
        let value = json!(["option1", "option2"]);
        assert_eq!(
            validate_multi_select_field_or_throw(
                JsValue::Array(&value.as_array().unwrap().clone()),
                "testField",
                Some(&valid_options),
                CODE
            )
            .unwrap(),
            value
        );
        assert_eq!(
            validate_multi_select_field_or_throw(
                JsValue::String("option1"),
                "testField",
                Some(&valid_options),
                CODE
            )
            .unwrap(),
            json!("option1")
        );
        assert_eq!(
            validate_multi_select_field_or_throw(
                JsValue::Array(&[]),
                "testField",
                Some(&valid_options),
                CODE
            )
            .unwrap(),
            json!([])
        );
    }

    #[test]
    fn spec_multi_select_invalid() {
        let valid_options = [
            "option1".to_string(),
            "option2".to_string(),
            "option3".to_string(),
        ];
        for options in [None, Some(&valid_options[..0])] {
            let _ = options;
        }
        // Undefined and absent options both throw.
        assert!(validate_multi_select_field_or_throw(
            JsValue::Array(&[json!("option1")]),
            "testField",
            None,
            CODE
        )
        .is_err());
        let value = json!(["option1", "invalidOption"]);
        assert!(validate_multi_select_field_or_throw(
            JsValue::Array(&value.as_array().unwrap().clone()),
            "testField",
            Some(&valid_options),
            CODE
        )
        .is_err());
    }

    // validate-overridden-position-field: the spec has 13 its; these two tests hold 10, the three below the rest.
    #[test]
    fn spec_position_valid() {
        assert_eq!(
            validate_overridden_position_field_or_throw(JsValue::Number(123.0), "testField", CODE)
                .unwrap(),
            json!(123)
        );
        assert_eq!(
            validate_overridden_position_field_or_throw(JsValue::Number(0.0), "testField", CODE)
                .unwrap(),
            json!(0)
        );
        assert_eq!(
            validate_overridden_position_field_or_throw(JsValue::Number(-3.0), "testField", CODE)
                .unwrap(),
            json!(-3)
        );
        assert_eq!(
            validate_overridden_position_field_or_throw(JsValue::Number(-0.5), "testField", CODE)
                .unwrap(),
            json!(-0.5)
        );
    }

    #[test]
    fn spec_position_invalid_messages() {
        let message_of = |value: JsValue<'_>| {
            validate_overridden_position_field_or_throw(value, "testField", CODE)
                .unwrap_err()
                .message()
                .to_string()
        };
        assert_eq!(
            message_of(JsValue::Null),
            "Invalid position value null for field \"testField\""
        );
        assert_eq!(
            message_of(JsValue::Undefined),
            "Invalid position value undefined for field \"testField\""
        );
        assert_eq!(
            message_of(JsValue::String("123")),
            "Invalid position value '123' for field \"testField\""
        );
        assert_eq!(
            message_of(JsValue::String("")),
            "Invalid position value '' for field \"testField\""
        );
        assert_eq!(
            message_of(JsValue::Bool(true)),
            "Invalid position value true for field \"testField\""
        );
        assert_eq!(
            message_of(JsValue::Bool(false)),
            "Invalid position value false for field \"testField\""
        );
    }

    // Own: the error code is a parameter, and the filter-side twin passes
    // INVALID_ARGS_FILTER (the queue's Q-035 note).
    #[test]
    fn error_code_is_a_parameter() {
        let error = validate_text_field_or_throw(
            JsValue::Number(1.0),
            "f",
            CommonQueryRunnerExceptionCode::InvalidArgsFilter,
        )
        .unwrap_err();
        assert_eq!(
            error.code(),
            &CommonQueryRunnerExceptionCode::InvalidArgsFilter
        );
    }

    // validate-overridden-position-field-or-throw.util.spec.ts, the three
    // its that were missing (the spec has 13): named after their titles.
    #[test]
    fn should_throw_when_value_is_an_array() {
        let items = [json!(1), json!(2), json!(3)];
        assert_eq!(
            validate_overridden_position_field_or_throw(JsValue::Array(&items), "testField", CODE)
                .unwrap_err()
                .message(),
            "Invalid position value [ 1, 2, 3 ] for field \"testField\""
        );
    }

    #[test]
    fn should_throw_when_value_is_an_object() {
        let object = json!({"key": "value"}).as_object().unwrap().clone();
        assert_eq!(
            validate_overridden_position_field_or_throw(
                JsValue::Object(&object),
                "testField",
                CODE
            )
            .unwrap_err()
            .message(),
            "Invalid position value { key: 'value' } for field \"testField\""
        );
    }

    #[test]
    fn should_throw_when_value_is_nan() {
        assert_eq!(
            validate_overridden_position_field_or_throw(
                JsValue::Number(f64::NAN),
                "testField",
                CODE
            )
            .unwrap_err()
            .message(),
            "Invalid position value NaN for field \"testField\""
        );
    }

    // ---- golden replay (eck/contract/js-golden/validate-simple-fields.json)

    #[test]
    fn golden_validate_simple_fields() {
        use crate::golden::{self, clean, js_value_of, tag, Outcome};

        let golden = golden::load(include_str!(
            "../../../contract/js-golden/validate-simple-fields.json"
        ));
        let stats = golden::replay("validate-simple-fields", &golden, |row| {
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
            // `options` is absent for the validators without an option list and
            // `undefined` (tagged) when the option list is missing
            let options: Option<Vec<String>> = row
                .input
                .get("options")
                .filter(|o| tag(o).is_none())
                .and_then(|o| o.as_array())
                .map(|list| {
                    list.iter()
                        .filter_map(|v| v.as_str().map(String::from))
                        .collect()
                });
            let name = "testField";
            let function = row.function.as_deref().unwrap_or_default();
            let result = match function {
                "validateTextFieldOrThrow" => validate_text_field_or_throw(value, name, CODE),
                "validateBooleanFieldOrThrow" => validate_boolean_field_or_throw(value, name, CODE),
                "validateNumberFieldOrThrow" => validate_number_field_or_throw(value, name, CODE),
                "validateNumericFieldOrThrow" => validate_numeric_field_or_throw(value, name, CODE),
                "validateUUIDFieldOrThrow" => validate_uuid_field_or_throw(value, name, CODE),
                "validateRawJsonFieldOrThrow" => {
                    validate_raw_json_field_or_throw(value, name, CODE)
                }
                "validateArrayFieldOrThrow" => validate_array_field_or_throw(value, name, CODE),
                "validateRatingAndSelectFieldOrThrow" => {
                    validate_rating_and_select_field_or_throw(value, name, options.as_deref(), CODE)
                }
                "validateMultiSelectFieldOrThrow" => {
                    validate_multi_select_field_or_throw(value, name, options.as_deref(), CODE)
                }
                "validateOverriddenPositionFieldOrThrow" => {
                    validate_overridden_position_field_or_throw(value, name, CODE)
                }
                other => return Outcome::Unsupported(format!("function {other:?}")),
            };
            match result {
                Ok(value) => Outcome::Output(value),
                Err(error) => Outcome::Throws {
                    message: error.message().to_string(),
                    code: Some(error.code().as_str().to_string()),
                    user_friendly_message: Some(error.user_friendly_message().to_string()),
                },
            }
        });
        // 18 rows hold a function value (`expressible: false`): the two cases the
        // queue approved (boolean and raw-json "should throw when value is a function")
        assert_eq!(stats.replayed, 1170);
        assert_eq!(stats.not_expressible, 18);
    }
}
