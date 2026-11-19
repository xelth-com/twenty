//! Q-018 `filter_operators`: which filter operators each field type
//! accepts, the field-reference operators, and the small operator/value
//! validators.
//!
//! Ports, file by file (all under `packages/twenty-server/src/engine/api/common/common-args-processors/filter-arg-processor/`
//! unless noted):
//!
//! - `constants/filter-operators.constant.ts` -> the `*_FILTER_OPERATORS`
//!   tables
//! - `types/filter-operator.type.ts` -> [`FilterOperator`] (as strings;
//!   `search` is in the union but in no list)
//! - `utils/get-operators-for-field-type.util.ts` ->
//!   [`get_operators_for_field_type`]
//! - `utils/parse-number-value.util.ts` -> [`parse_number_value`]
//! - `utils/validate-array-operator-value-or-throw.util.ts` ->
//!   [`validate_array_operator_value_or_throw`]
//! - `utils/validate-is-empty-array-operator-value-or-throw.util.ts` ->
//!   [`validate_is_empty_array_operator_value_or_throw`]
//! - `utils/validate-is-operator-filter-value-or-throw.util.ts` ->
//!   [`validate_is_operator_filter_value_or_throw`]
//! - `utils/validate-operator-for-field-type-or-throw.util.ts` ->
//!   [`validate_operator_for_field_type_or_throw`]
//! - `utils/validate-string-operator-value-or-throw.util.ts` ->
//!   [`validate_string_operator_value_or_throw`]
//! - `packages/twenty-shared/src/constants/FieldReferenceFilterOperators.ts`
//!   -> [`FIELD_REFERENCE_FILTER_OPERATORS`] /
//!   [`is_field_reference_filter_operator`]
//! - `packages/twenty-shared/src/utils/filter/utils/parseFieldReferenceFilterValue.ts`
//!   -> [`parse_field_reference_filter_value`]

use crate::js::js_parse_float;
use crate::port_errors::{CommonQueryRunnerException, CommonQueryRunnerExceptionCode};
use crate::port_metadata::{PortFieldMetadata, RelationType};
use crm_core::metadata::FieldType;
use serde_json::Value;

/// `FilterOperator` (a string union upstream; kept as `&str`).
pub type FilterOperator = &'static str;

/// `FieldReferenceFilterOperators`, in declaration order.
pub const FIELD_REFERENCE_FILTER_OPERATORS: [(&str, &str); 4] = [
    ("gtField", "gt"),
    ("gteField", "gte"),
    ("ltField", "lt"),
    ("lteField", "lte"),
];

/// `isFieldReferenceFilterOperator`.
pub fn is_field_reference_filter_operator(operator: &str) -> bool {
    FIELD_REFERENCE_FILTER_OPERATORS
        .iter()
        .any(|(key, _)| *key == operator)
}

/// The field-reference operator keys, in declaration order.
pub const FIELD_REFERENCE_OPERATORS: [FilterOperator; 4] =
    ["gtField", "gteField", "ltField", "lteField"];

/// `STRING_FILTER_OPERATORS`.
pub const STRING_FILTER_OPERATORS: [FilterOperator; 12] = [
    "eq",
    "neq",
    "gt",
    "gte",
    "lt",
    "lte",
    "in",
    "is",
    "like",
    "ilike",
    "startsWith",
    "endsWith",
];

/// `NUMBER_FILTER_OPERATORS`.
pub const NUMBER_FILTER_OPERATORS: [FilterOperator; 12] = [
    "eq", "neq", "gt", "gte", "lt", "lte", "in", "is", "gtField", "gteField", "ltField", "lteField",
];

/// `BOOLEAN_FILTER_OPERATORS`.
pub const BOOLEAN_FILTER_OPERATORS: [FilterOperator; 2] = ["eq", "is"];

/// `DATE_FILTER_OPERATORS`.
pub const DATE_FILTER_OPERATORS: [FilterOperator; 12] = [
    "eq", "neq", "gt", "gte", "lt", "lte", "in", "is", "gtField", "gteField", "ltField", "lteField",
];

/// `UUID_FILTER_OPERATORS`.
pub const UUID_FILTER_OPERATORS: [FilterOperator; 8] =
    ["eq", "neq", "gt", "gte", "lt", "lte", "in", "is"];

/// `ARRAY_FILTER_OPERATORS`.
pub const ARRAY_FILTER_OPERATORS: [FilterOperator; 3] = ["containsIlike", "is", "isEmptyArray"];

/// `MULTI_SELECT_FILTER_OPERATORS`.
pub const MULTI_SELECT_FILTER_OPERATORS: [FilterOperator; 3] =
    ["containsAny", "is", "isEmptyArray"];

/// `ENUM_FILTER_OPERATORS`.
pub const ENUM_FILTER_OPERATORS: [FilterOperator; 10] = [
    "eq",
    "neq",
    "gt",
    "gte",
    "lt",
    "lte",
    "in",
    "containsAny",
    "is",
    "isEmptyArray",
];

/// `RAW_JSON_FILTER_OPERATORS`.
pub const RAW_JSON_FILTER_OPERATORS: [FilterOperator; 3] = ["is", "like", "ilike"];

/// `RICH_TEXT_FILTER_OPERATORS`.
pub const RICH_TEXT_FILTER_OPERATORS: [FilterOperator; 1] = ["ilike"];

/// The composite-family operator list (inline in
/// `getOperatorsForFieldType` upstream).
pub const COMPOSITE_FILTER_OPERATORS: [FilterOperator; 3] = ["eq", "neq", "is"];

/// `getOperatorsForFieldType`. An unknown type answers the empty list
/// (upstream's `assertUnreachable` is compile-time only).
pub fn get_operators_for_field_type(field_type: &FieldType) -> &'static [FilterOperator] {
    match field_type {
        FieldType::Text => &STRING_FILTER_OPERATORS,
        FieldType::Number | FieldType::Numeric | FieldType::Position => &NUMBER_FILTER_OPERATORS,
        FieldType::Boolean => &BOOLEAN_FILTER_OPERATORS,
        FieldType::Date | FieldType::DateTime => &DATE_FILTER_OPERATORS,
        FieldType::Uuid | FieldType::Relation | FieldType::MorphRelation => &UUID_FILTER_OPERATORS,
        FieldType::Array => &ARRAY_FILTER_OPERATORS,
        FieldType::MultiSelect => &MULTI_SELECT_FILTER_OPERATORS,
        FieldType::Select | FieldType::Rating => &ENUM_FILTER_OPERATORS,
        FieldType::RawJson | FieldType::Files => &RAW_JSON_FILTER_OPERATORS,
        FieldType::RichText => &RICH_TEXT_FILTER_OPERATORS,
        FieldType::TsVector
        | FieldType::Actor
        | FieldType::Address
        | FieldType::Currency
        | FieldType::Emails
        | FieldType::FullName
        | FieldType::Links
        | FieldType::Phones => &COMPOSITE_FILTER_OPERATORS,
        FieldType::Unknown(_) => &[],
    }
}

/// `parseNumberValue`: strings go through `parseFloat` (JS prefix
/// semantics; `'not-a-number'` gives NaN), other values pass through.
pub fn parse_number_value(value: &Value, field_type: &FieldType) -> Value {
    if let Value::String(text) = value {
        if matches!(
            field_type,
            FieldType::Number | FieldType::Numeric | FieldType::Position
        ) {
            let parsed = js_parse_float(text);
            return if parsed.is_nan() {
                // serde_json cannot carry NaN; upstream returns NaN here.
                Value::Null
            } else if parsed.fract() == 0.0 && parsed.abs() < 1e21 {
                Value::from(parsed as i64)
            } else {
                serde_json::Number::from_f64(parsed)
                    .map(Value::Number)
                    .unwrap_or(Value::Null)
            };
        }
    }
    value.clone()
}

fn invalid_args_filter(message: String, friendly: &str) -> CommonQueryRunnerException {
    CommonQueryRunnerException::new(
        message,
        CommonQueryRunnerExceptionCode::InvalidArgsFilter,
        friendly,
    )
}

/// `validateArrayOperatorValueOrThrow`.
pub fn validate_array_operator_value_or_throw(
    value: &Value,
    operator: &str,
    field_name: &str,
) -> Result<(), CommonQueryRunnerException> {
    if !value.is_array() {
        return Err(invalid_args_filter(
            format!(
                "Filter operator \"{operator}\" requires an array value for field {field_name}"
            ),
            "Invalid filter: \"{operator}\" operator requires an array",
        ));
    }
    Ok(())
}

/// `validateIsEmptyArrayOperatorValueOrThrow`.
pub fn validate_is_empty_array_operator_value_or_throw(
    value: &Value,
    field_name: &str,
) -> Result<(), CommonQueryRunnerException> {
    if !value.is_boolean() {
        return Err(invalid_args_filter(
            format!(
                "Filter operator \"isEmptyArray\" requires a boolean value for field {field_name}"
            ),
            "Invalid filter: \"isEmptyArray\" operator requires a boolean",
        ));
    }
    Ok(())
}

/// `validateIsOperatorFilterValueOrThrow`: only `'NULL'` or `'NOT_NULL'`.
pub fn validate_is_operator_filter_value_or_throw(
    value: &Value,
) -> Result<(), CommonQueryRunnerException> {
    if !matches!(value, Value::String(text) if text == "NULL" || text == "NOT_NULL") {
        return Err(invalid_args_filter(
            "Invalid filter value for \"is\" operator. Expected \"NULL\" or \"NOT_NULL\""
                .to_string(),
            "Invalid value for \"is\" operator",
        ));
    }
    Ok(())
}

/// `validateOperatorForFieldTypeOrThrow`. The error message lists the
/// allowed operators in declaration order.
pub fn validate_operator_for_field_type_or_throw(
    operator: &str,
    field_metadata: &PortFieldMetadata,
    field_name: &str,
) -> Result<(), CommonQueryRunnerException> {
    let allowed_operators = get_operators_for_field_type(&field_metadata.field_type);

    if !allowed_operators.contains(&operator) {
        let field_type = field_metadata.field_type.as_upstream();
        return Err(invalid_args_filter(
            format!(
                "Operator \"{operator}\" is not valid for field \"{field_name}\" of type {field_type} - Allowed operators: {}",
                allowed_operators.join(", ")
            ),
            &format!(
                "Invalid filter : Operator \"{operator}\" is not valid for this \"{field_name}\" {field_type} field"
            ),
        ));
    }
    Ok(())
}

/// `validateStringOperatorValueOrThrow`. `got ${typeof value}`: the JS
/// typeof of a JSON value.
pub fn validate_string_operator_value_or_throw(
    value: &Value,
    operator: &str,
    field_name: &str,
) -> Result<(), CommonQueryRunnerException> {
    if !value.is_string() {
        return Err(invalid_args_filter(
            format!(
                "Filter operator \"{operator}\" requires a string value for field \"{field_name}\", got {}",
                js_typeof(value)
            ),
            "Invalid filter: \"{operator}\" operator requires a String",
        ));
    }
    Ok(())
}

/// JavaScript `typeof` of a JSON value.
pub fn js_typeof(value: &Value) -> &'static str {
    match value {
        Value::Null => "object",
        Value::Bool(_) => "boolean",
        Value::Number(_) => "number",
        Value::String(_) => "string",
        Value::Array(_) | Value::Object(_) => "object",
    }
}

/// The result of [`parse_field_reference_filter_value`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FieldReferenceFilter {
    pub relation_field_name: Option<String>,
    pub field_name: String,
}

/// `parseFieldReferenceFilterValue`: `field` or `relation.field`, anything
/// else `None`.
pub fn parse_field_reference_filter_value(value: &Value) -> Option<FieldReferenceFilter> {
    let Value::String(text) = value else {
        return None;
    };
    if text.is_empty() {
        return None;
    }

    let segments: Vec<&str> = text.split('.').collect();
    let (first_segment, second_segment, other_segments) = (
        segments.first(),
        segments.get(1),
        segments.get(2..).unwrap_or(&[]),
    );

    let first_segment = match first_segment {
        Some(segment) if !segment.is_empty() => *segment,
        _ => return None,
    };
    if !other_segments.is_empty() {
        return None;
    }

    match second_segment {
        None => Some(FieldReferenceFilter {
            relation_field_name: None,
            field_name: first_segment.to_string(),
        }),
        Some(second_segment) if !second_segment.is_empty() => Some(FieldReferenceFilter {
            relation_field_name: Some(first_segment.to_string()),
            field_name: second_segment.to_string(),
        }),
        Some(_) => None,
    }
}

/// Keeps the `RelationType` import meaningful for downstream items (the
/// operator tables are field-type driven, not relation driven).
const _: Option<RelationType> = None;

#[cfg(test)]
mod tests {
    use super::*;

    fn field_of(field_type: FieldType) -> PortFieldMetadata {
        PortFieldMetadata {
            id: "f".to_string(),
            universal_identifier: "f".to_string(),
            name: "testField".to_string(),
            object_metadata_id: "o".to_string(),
            field_type,
            is_nullable: true,
            relation_target_object_metadata_id: None,
            morph_id: None,
            settings: Default::default(),
        }
    }

    // get-operators-for-field-type.util.spec.ts: 5 its (the it.each as one
    // test over both types).
    #[test]
    fn spec_string_operators_for_text() {
        let result = get_operators_for_field_type(&FieldType::Text);
        assert!(result.contains(&"eq"));
        assert!(result.contains(&"like"));
        assert!(result.contains(&"startsWith"));
    }

    #[test]
    fn spec_number_operators_for_number() {
        let result = get_operators_for_field_type(&FieldType::Number);
        assert!(result.contains(&"eq"));
        assert!(result.contains(&"gt"));
        assert!(result.contains(&"in"));
    }

    #[test]
    fn spec_boolean_operators() {
        assert_eq!(
            get_operators_for_field_type(&FieldType::Boolean),
            ["eq", "is"]
        );
    }

    #[test]
    fn spec_array_operators() {
        let result = get_operators_for_field_type(&FieldType::Array);
        assert!(result.contains(&"containsIlike"));
        assert!(result.contains(&"isEmptyArray"));
    }

    #[test]
    fn spec_enum_and_ordering_operators_for_select_and_rating() {
        for field_type in [FieldType::Select, FieldType::Rating] {
            let result = get_operators_for_field_type(&field_type);
            for operator in ["eq", "in", "gt", "gte", "lt", "lte"] {
                assert!(result.contains(&operator), "{field_type:?} {operator}");
            }
        }
    }

    // parse-number-value.util.spec.ts: 4 its.
    #[test]
    fn spec_parse_number_value_passes_non_strings_through() {
        assert_eq!(
            parse_number_value(&serde_json::json!(42), &FieldType::Number),
            serde_json::json!(42)
        );
    }

    #[test]
    #[allow(clippy::approx_constant)] // -3.14 is the spec's input value
    fn spec_parse_number_value_parses_strings_for_number_and_numeric() {
        assert_eq!(
            parse_number_value(&serde_json::json!("42"), &FieldType::Number),
            serde_json::json!(42)
        );
        assert_eq!(
            parse_number_value(&serde_json::json!("-3.14"), &FieldType::Numeric),
            serde_json::json!(-3.14)
        );
    }

    #[test]
    fn spec_parse_number_value_parses_strings_for_position() {
        assert_eq!(
            parse_number_value(&serde_json::json!("1.5"), &FieldType::Position),
            serde_json::json!(1.5)
        );
    }

    #[test]
    fn spec_parse_number_value_gives_nan_for_unparsable_strings() {
        // NaN is not representable in JSON; Null is our marker and the
        // behaviour is logged.
        assert_eq!(
            parse_number_value(&serde_json::json!("not-a-number"), &FieldType::Position),
            serde_json::Value::Null
        );
    }

    // validate-array-operator-value: 3 its.
    #[test]
    fn spec_array_operator_accepts_arrays_only() {
        assert!(validate_array_operator_value_or_throw(
            &serde_json::json!([1, 2]),
            "in",
            "fieldName"
        )
        .is_ok());
        assert!(validate_array_operator_value_or_throw(
            &serde_json::json!("not-array"),
            "in",
            "fieldName"
        )
        .is_err());
        let error = validate_array_operator_value_or_throw(
            &serde_json::json!({}),
            "containsAny",
            "fieldName",
        )
        .unwrap_err();
        assert_eq!(
            error.message(),
            "Filter operator \"containsAny\" requires an array value for field fieldName"
        );
        assert_eq!(
            error.code(),
            &CommonQueryRunnerExceptionCode::InvalidArgsFilter
        );
    }

    // validate-is-empty-array-operator-value: 4 its.
    #[test]
    fn spec_is_empty_array_accepts_booleans_only() {
        for value in [serde_json::json!(true), serde_json::json!(false)] {
            assert!(validate_is_empty_array_operator_value_or_throw(&value, "fieldName").is_ok());
        }
        assert!(validate_is_empty_array_operator_value_or_throw(
            &serde_json::json!("true"),
            "fieldName"
        )
        .is_err());
        let error =
            validate_is_empty_array_operator_value_or_throw(&serde_json::json!([]), "fieldName")
                .unwrap_err();
        assert_eq!(
            error.message(),
            "Filter operator \"isEmptyArray\" requires a boolean value for field fieldName"
        );
    }

    // validate-is-operator-filter-value: 5 its.
    #[test]
    fn spec_is_operator_value_must_be_null_or_not_null() {
        for value in ["NULL", "NOT_NULL"] {
            assert!(validate_is_operator_filter_value_or_throw(&serde_json::json!(value)).is_ok());
        }
        for value in [
            serde_json::json!("invalid"),
            serde_json::Value::Null,
            serde_json::json!(""),
        ] {
            let error = validate_is_operator_filter_value_or_throw(&value).unwrap_err();
            assert_eq!(
                error.message(),
                "Invalid filter value for \"is\" operator. Expected \"NULL\" or \"NOT_NULL\""
            );
        }
    }

    // validate-operator-for-field-type: 5 its (the it.each over the four
    // ordering operators as one test).
    #[test]
    fn spec_operator_for_field_type() {
        assert!(validate_operator_for_field_type_or_throw(
            "eq",
            &field_of(FieldType::Text),
            "testField"
        )
        .is_ok());
        let error = validate_operator_for_field_type_or_throw(
            "invalidOperator",
            &field_of(FieldType::Text),
            "testField",
        )
        .unwrap_err();
        assert_eq!(
            error.message(),
            "Operator \"invalidOperator\" is not valid for field \"testField\" of type TEXT - \
             Allowed operators: eq, neq, gt, gte, lt, lte, in, is, like, ilike, startsWith, endsWith"
        );

        assert!(validate_operator_for_field_type_or_throw(
            "eq",
            &field_of(FieldType::Boolean),
            "testField"
        )
        .is_ok());
        assert!(validate_operator_for_field_type_or_throw(
            "like",
            &field_of(FieldType::Boolean),
            "testField"
        )
        .is_err());

        for operator in ["gt", "gte", "lt", "lte"] {
            assert!(
                validate_operator_for_field_type_or_throw(
                    operator,
                    &field_of(FieldType::Select),
                    "severity"
                )
                .is_ok(),
                "operator {operator}"
            );
        }
    }

    // validate-string-operator-value has no spec of its own.
    #[test]
    fn string_operator_value_requires_a_string() {
        assert!(
            validate_string_operator_value_or_throw(&serde_json::json!("x"), "like", "f").is_ok()
        );
        let error = validate_string_operator_value_or_throw(&serde_json::json!(42), "like", "f")
            .unwrap_err();
        assert_eq!(
            error.message(),
            "Filter operator \"like\" requires a string value for field \"f\", got number"
        );
    }

    // parseFieldReferenceFilterValue.test.ts: 3 its (the it.each as one
    // test).
    #[test]
    fn spec_parses_field_reference_values() {
        assert_eq!(
            parse_field_reference_filter_value(&serde_json::json!("lastActivityAt")),
            Some(FieldReferenceFilter {
                relation_field_name: None,
                field_name: "lastActivityAt".to_string(),
            })
        );
        assert_eq!(
            parse_field_reference_filter_value(&serde_json::json!("thread.lastActivityAt")),
            Some(FieldReferenceFilter {
                relation_field_name: Some("thread".to_string()),
                field_name: "lastActivityAt".to_string(),
            })
        );
    }

    #[test]
    fn spec_rejects_invalid_field_reference_values() {
        for value in [
            serde_json::json!(42),
            serde_json::json!(""),
            serde_json::json!("thread."),
            serde_json::json!("thread.owner.createdAt"),
        ] {
            assert_eq!(parse_field_reference_filter_value(&value), None, "{value}");
        }
    }

    // Own: the remaining type mappings of the operator table.
    #[test]
    fn operator_tables_cover_every_field_type() {
        use serde_json::json;
        let _ = json!({});
        assert_eq!(
            get_operators_for_field_type(&FieldType::DateTime),
            DATE_FILTER_OPERATORS
        );
        assert_eq!(
            get_operators_for_field_type(&FieldType::Uuid),
            UUID_FILTER_OPERATORS
        );
        assert_eq!(
            get_operators_for_field_type(&FieldType::Relation),
            UUID_FILTER_OPERATORS
        );
        assert_eq!(
            get_operators_for_field_type(&FieldType::MorphRelation),
            UUID_FILTER_OPERATORS
        );
        assert_eq!(
            get_operators_for_field_type(&FieldType::MultiSelect),
            MULTI_SELECT_FILTER_OPERATORS
        );
        assert_eq!(
            get_operators_for_field_type(&FieldType::RawJson),
            RAW_JSON_FILTER_OPERATORS
        );
        assert_eq!(
            get_operators_for_field_type(&FieldType::Files),
            RAW_JSON_FILTER_OPERATORS
        );
        assert_eq!(
            get_operators_for_field_type(&FieldType::RichText),
            RICH_TEXT_FILTER_OPERATORS
        );
        for field_type in [
            FieldType::TsVector,
            FieldType::Actor,
            FieldType::Address,
            FieldType::Currency,
            FieldType::Emails,
            FieldType::FullName,
            FieldType::Links,
            FieldType::Phones,
        ] {
            assert_eq!(
                get_operators_for_field_type(&field_type),
                COMPOSITE_FILTER_OPERATORS,
                "{field_type:?}"
            );
        }
        assert!(get_operators_for_field_type(&FieldType::Unknown("X".into())).is_empty());
    }

    #[test]
    fn field_reference_operators_map_and_recognise() {
        assert_eq!(
            FIELD_REFERENCE_FILTER_OPERATORS,
            [
                ("gtField", "gt"),
                ("gteField", "gte"),
                ("ltField", "lt"),
                ("lteField", "lte")
            ]
        );
        for operator in FIELD_REFERENCE_OPERATORS {
            assert!(is_field_reference_filter_operator(operator));
        }
        assert!(!is_field_reference_filter_operator("gt"));
    }
}
