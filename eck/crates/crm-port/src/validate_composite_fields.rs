//! Q-022 `validate_composite_fields`: the write-input validators of the composite field types
//! (FULL_NAME, ADDRESS, ACTOR, CURRENCY, EMAILS, PHONES) and the two e-mail sub-field validators.
//!
//! Ports, all under
//! `packages/twenty-server/src/engine/api/common/common-args-processors/data-arg-processor/validator-utils/`:
//! `validate-full-name-field-or-throw.util.ts` -> [`validate_full_name_field_or_throw`],
//! `validate-address-field-or-throw.util.ts` -> [`validate_address_field_or_throw`],
//! `validate-actor-field-or-throw.util.ts` -> [`validate_actor_field_or_throw`],
//! `validate-currency-field-or-throw.util.ts` -> [`validate_currency_field_or_throw`],
//! `validate-emails-field-or-throw.util.ts` -> [`validate_emails_field_or_throw`],
//! `validate-emails-primary-email-subfield-or-throw.util.ts` ->
//! [`validate_emails_primary_email_subfield_or_throw`],
//! `validate-emails-additional-emails-subfield-or-throw.util.ts` ->
//! [`validate_emails_additional_emails_subfield_or_throw`],
//! `validate-phones-field-or-throw.util.ts` -> [`validate_phones_field_or_throw`].
//!
//! Every composite validator runs `validateRawJsonFieldOrThrow` first (null returns null, a
//! non-object throws), then walks `Object.entries(preValidatedValue)` and dispatches each
//! sub-field by name; an unknown name throws `Invalid subfield <x> for <kind> field "<name>"`, the
//! known ones go through the scalar validators of Q-019 with the dotted name `field.sub`. The
//! ORIGINAL value is returned on success.
//!
//! JS semantics kept (each pinned by `validate-composite-fields.json`):
//! - `Object.entries` lists integer-like keys first in ascending order, then the other keys in
//!   insertion order ([`crate::js::js_order_own_keys`]), so the first bad entry reported depends on it.
//! - `validateRawJsonFieldOrThrow` also lets an ARRAY and a JSON-parsable STRING through; their
//!   `Object.entries` are `['0', ...]`, so a non-empty one fails with `Invalid subfield 0` and an
//!   empty array is accepted.
//! - The e-mail check is `emailSchema` (zod `z.email({pattern: unicodeEmail}).max(255)`,
//!   [`crate::url_helpers::is_valid_email`]); Q-020's golden rows for it were produced with zod
//!   4.1.11 and re-checked against the pinned zod 4.6.7: 526 of 526 rows identical.
//!
//! Not covered: the declared differences of `JSON.parse` versus `serde_json` for a string value
//! (see the header of `js.rs`), and nested `undefined` / `NaN` properties (a request body cannot
//! hold them and a `serde_json::Value` cannot express a property that is present but undefined).

use crate::composite_type_definitions::{
    composite_type_definition, is_currency_code, FieldActorSource,
};
use crate::js::{js_order_own_keys, JsValue};
use crate::port_errors::{CommonQueryRunnerException, CommonQueryRunnerExceptionCode};
use crate::url_helpers::is_valid_email;
use crate::validate_simple_fields::{
    validate_numeric_field_or_throw, validate_rating_and_select_field_or_throw,
    validate_raw_json_field_of_shape_or_throw, validate_raw_json_field_or_throw,
    validate_text_field_or_throw, validate_uuid_field_or_throw,
};
use crm_core::metadata::FieldType;
use serde_json::Value;

const CODE: CommonQueryRunnerExceptionCode = CommonQueryRunnerExceptionCode::InvalidArgsData;

type Exception = CommonQueryRunnerException;

pub(crate) fn invalid_subfield(
    sub_field: &str,
    kind: &str,
    field_name: &str,
    expected_shape_message: &str,
    friendly: &str,
) -> Exception {
    CommonQueryRunnerException::new(
        format!(
            "Invalid subfield {sub_field} for {kind} field \"{field_name}\". {expected_shape_message}"
        ),
        CODE,
        friendly,
    )
}

/// `buildExpectedCompositeShapeMessageOrThrow`: the sub-fields of the type, in the order of its definition.
pub(crate) fn expected_composite_shape_message(field_type: &FieldType) -> String {
    let names: Vec<&str> = composite_type_definition(field_type)
        .map(|definition| definition.properties.iter().map(|p| p.name).collect())
        .unwrap_or_default();
    format!("Expected an object with sub-fields: {}.", names.join(", "))
}

/// What a sub-field dispatch decided: `Ok(true)` the name is known and its value valid, `Ok(false)`
/// the name is unknown (the `default:` branch), `Err` the value is invalid.
type Dispatch = Result<bool, Exception>;

/// The shared walk of the six composite validators: raw-JSON pre-check, `Object.entries`, dispatch,
/// original value back.
pub(crate) fn walk_composite<E, F>(
    value: JsValue<'_>,
    field_name: &str,
    field_type: &FieldType,
    kind: &str,
    friendly: &str,
    mut dispatch: F,
) -> Result<Value, E>
where
    E: From<Exception>,
    F: FnMut(&str, &Value, &str) -> Result<bool, E>,
{
    let expected_shape = expected_composite_shape_message(field_type);
    let pre_validated_value =
        validate_raw_json_field_of_shape_or_throw(value, field_name, Some(&expected_shape), CODE)?;
    let entries: Vec<(String, Value)> = match &pre_validated_value {
        Value::Null => return Ok(Value::Null),
        Value::Object(map) => {
            let ordered =
                js_order_own_keys(map.iter().map(|(k, v)| (k.clone(), v.clone())).collect());
            ordered.into_iter().collect()
        }
        Value::Array(items) => items
            .iter()
            .enumerate()
            .map(|(index, item)| (index.to_string(), item.clone()))
            .collect(),
        // `Object.entries('<json text>')`: one entry per UTF-16 unit, keys '0', '1', ...; no key is a
        // sub-field name, so the first entry decides (the text is never empty here: '' is not JSON)
        Value::String(text) => text
            .encode_utf16()
            .enumerate()
            .take(1)
            .map(|(index, _)| (index.to_string(), Value::Null))
            .collect(),
        _ => Vec::new(),
    };
    for (sub_field, sub_field_value) in &entries {
        let dotted = format!("{field_name}.{sub_field}");
        if !dispatch(sub_field, sub_field_value, &dotted)? {
            return Err(
                invalid_subfield(sub_field, kind, field_name, &expected_shape, friendly).into(),
            );
        }
    }
    Ok(pre_validated_value)
}

fn text(sub_value: &Value, dotted: &str) -> Dispatch {
    validate_text_field_or_throw(JsValue::from(sub_value), dotted, CODE).map(|_| true)
}

fn numeric(sub_value: &Value, dotted: &str) -> Dispatch {
    validate_numeric_field_or_throw(JsValue::from(sub_value), dotted, CODE).map(|_| true)
}

/// `validateFullNameFieldOrThrow`: `firstName` and `lastName`, both text.
pub fn validate_full_name_field_or_throw(
    value: JsValue<'_>,
    field_name: &str,
) -> Result<Value, Exception> {
    walk_composite(
        value,
        field_name,
        &FieldType::FullName,
        "full name",
        "Invalid value for full name.",
        |sub, sub_value, dotted| match sub {
            "firstName" | "lastName" => text(sub_value, dotted),
            _ => Ok(false),
        },
    )
}

/// `validateAddressFieldOrThrow`: six text sub-fields and the numeric `addressLat` / `addressLng`.
pub fn validate_address_field_or_throw(
    value: JsValue<'_>,
    field_name: &str,
) -> Result<Value, Exception> {
    walk_composite(
        value,
        field_name,
        &FieldType::Address,
        "address",
        "Invalid value for address.",
        |sub, sub_value, dotted| match sub {
            "addressStreet1" | "addressStreet2" | "addressCity" | "addressState"
            | "addressPostcode" | "addressCountry" => text(sub_value, dotted),
            "addressLat" | "addressLng" => numeric(sub_value, dotted),
            _ => Ok(false),
        },
    )
}

/// `validateActorFieldOrThrow`: `source` (a `FieldActorSource` key), `context` (raw JSON), `name`
/// (text) and `workspaceMemberId` (uuid).
pub fn validate_actor_field_or_throw(
    value: JsValue<'_>,
    field_name: &str,
) -> Result<Value, Exception> {
    let sources: Vec<String> = FieldActorSource::ALL
        .iter()
        .map(|source| source.as_str().to_string())
        .collect();
    walk_composite(
        value,
        field_name,
        &FieldType::Actor,
        "actor",
        "Invalid value for actor.",
        |sub, sub_value, dotted| match sub {
            "source" => validate_rating_and_select_field_or_throw(
                JsValue::from(sub_value),
                dotted,
                Some(&sources),
                CODE,
            )
            .map(|_| true),
            "context" => validate_raw_json_field_or_throw(JsValue::from(sub_value), dotted, CODE)
                .map(|_| true),
            "name" => text(sub_value, dotted),
            "workspaceMemberId" => {
                validate_uuid_field_or_throw(JsValue::from(sub_value), dotted, CODE).map(|_| true)
            }
            _ => Ok(false),
        },
    )
}

/// `validateCurrencyFieldOrThrow`: numeric `amountMicros`; `currencyCode` is text and, when it is a
/// non-empty string, one of the `CurrencyCode` values (`Object.values(CurrencyCode).includes`: exact,
/// so `usd` and `toString` fail).
pub fn validate_currency_field_or_throw(
    value: JsValue<'_>,
    field_name: &str,
) -> Result<Value, Exception> {
    walk_composite(
        value,
        field_name,
        &FieldType::Currency,
        "currency",
        "Invalid value for currency.",
        |sub, sub_value, dotted| match sub {
            "amountMicros" => numeric(sub_value, dotted),
            "currencyCode" => {
                let currency_code =
                    validate_text_field_or_throw(JsValue::from(sub_value), dotted, CODE)?;
                if let Value::String(code) = &currency_code {
                    // isNonEmptyString: a string of length above 0 (@sniptt/guards convenience.js:14)
                    if !code.is_empty() && !is_currency_code(code) {
                        return Err(CommonQueryRunnerException::new(
                            format!(
                                "Invalid currency code \"{code}\" for currency field \"{field_name}\""
                            ),
                            CODE,
                            "Invalid value for currency.",
                        ));
                    }
                }
                Ok(true)
            }
            _ => Ok(false),
        },
    )
}

fn invalid_email(value: &JsValue<'_>, field_name: &str) -> Exception {
    let inspected_value = value.inspect();
    CommonQueryRunnerException::new(
        format!("Invalid string value {inspected_value} for email field \"{field_name}\""),
        CODE,
        format!("Invalid value: \"{inspected_value}\""),
    )
}

/// `validateEmailsPrimaryEmailSubfieldOrThrow`: null, or a string that is empty or a valid e-mail.
pub fn validate_emails_primary_email_subfield_or_throw(
    value: JsValue<'_>,
    field_name: &str,
) -> Result<Value, Exception> {
    match value {
        JsValue::Null => Ok(Value::Null),
        JsValue::String(text) => {
            // `!emailSchema.safeParse(value).success && isNonEmptyString(value)`
            if !is_valid_email(text) && !text.is_empty() {
                return Err(invalid_email(&value, field_name));
            }
            Ok(Value::String(text.to_string()))
        }
        _ => Err(invalid_email(&value, field_name)),
    }
}

/// `validateEmailsAdditionalEmailsSubfieldOrThrow`: null, one e-mail string, or an array of e-mail
/// strings (an item that is null, or any non-string, is rejected: the first by the array message,
/// a non-string by the primary-e-mail message, in item order because `Array.prototype.some` stops
/// at the first item whose check returns null).
pub fn validate_emails_additional_emails_subfield_or_throw(
    value: JsValue<'_>,
    field_name: &str,
) -> Result<Value, Exception> {
    match value {
        JsValue::Null => return Ok(Value::Null),
        JsValue::String(_) => {
            return validate_emails_primary_email_subfield_or_throw(value, field_name)
        }
        JsValue::Array(items) => {
            let mut has_null = false;
            for item in items {
                let checked = validate_emails_primary_email_subfield_or_throw(
                    JsValue::from(item),
                    field_name,
                )?;
                if checked.is_null() {
                    has_null = true;
                    break;
                }
            }
            if !has_null {
                return Ok(value.to_json());
            }
        }
        _ => {}
    }
    let inspected_value = value.inspect();
    Err(CommonQueryRunnerException::new(
        format!(
            "Invalid value {inspected_value} for field \"{field_name} - Array values need to be string\""
        ),
        CODE,
        format!("Invalid value: \"{inspected_value}\""),
    ))
}

/// `validateEmailsFieldOrThrow`: `primaryEmail`, `additionalEmails` and `categories` (raw JSON).
pub fn validate_emails_field_or_throw(
    value: JsValue<'_>,
    field_name: &str,
) -> Result<Value, Exception> {
    walk_composite(
        value,
        field_name,
        &FieldType::Emails,
        "emails",
        "Invalid value for emails.",
        |sub, sub_value, dotted| match sub {
            "primaryEmail" => {
                validate_emails_primary_email_subfield_or_throw(JsValue::from(sub_value), dotted)
                    .map(|_| true)
            }
            "additionalEmails" => validate_emails_additional_emails_subfield_or_throw(
                JsValue::from(sub_value),
                dotted,
            )
            .map(|_| true),
            "categories" => {
                validate_raw_json_field_or_throw(JsValue::from(sub_value), dotted, CODE)
                    .map(|_| true)
            }
            _ => Ok(false),
        },
    )
}

/// `validatePhonesFieldOrThrow`: four text sub-fields and `additionalPhones` (raw JSON).
pub fn validate_phones_field_or_throw(
    value: JsValue<'_>,
    field_name: &str,
) -> Result<Value, Exception> {
    walk_composite(
        value,
        field_name,
        &FieldType::Phones,
        "phones",
        "Invalid value for phones.",
        |sub, sub_value, dotted| match sub {
            "primaryPhoneNumber"
            | "primaryPhoneCountryCode"
            | "primaryPhoneCallingCode"
            | "primaryPhoneCategory" => text(sub_value, dotted),
            "additionalPhones" => {
                validate_raw_json_field_or_throw(JsValue::from(sub_value), dotted, CODE)
                    .map(|_| true)
            }
            _ => Ok(false),
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    type Validator = fn(JsValue<'_>, &str) -> Result<Value, Exception>;

    /// `expect(result).toEqual(value)` (also `toBeNull`).
    fn accepts(validator: Validator, value: Value) {
        assert_eq!(
            validator(JsValue::from(&value), "testField").expect("accepted"),
            value
        );
    }

    /// `expect(() => ...).toThrow(CommonQueryRunnerException)`: every error of this module is one.
    fn rejects(validator: Validator, value: Value) -> Exception {
        let error = validator(JsValue::from(&value), "testField").expect_err("rejected");
        assert_eq!(*error.code(), CODE);
        error
    }

    // ---- validate-full-name-field-or-throw.util.spec.ts: 7 cases ---------------------------------

    #[test]
    fn full_name_returns_null_when_value_is_null() {
        accepts(validate_full_name_field_or_throw, Value::Null);
    }
    #[test]
    fn full_name_valid_with_both_fields() {
        accepts(
            validate_full_name_field_or_throw,
            json!({"firstName": "John", "lastName": "Doe"}),
        );
    }
    #[test]
    fn full_name_valid_with_only_first_name() {
        accepts(
            validate_full_name_field_or_throw,
            json!({"firstName": "John"}),
        );
    }
    #[test]
    fn full_name_valid_with_only_last_name() {
        accepts(
            validate_full_name_field_or_throw,
            json!({"lastName": "Doe"}),
        );
    }
    #[test]
    fn full_name_throws_when_value_is_not_an_object() {
        rejects(validate_full_name_field_or_throw, json!("invalid"));
    }
    #[test]
    fn full_name_throws_when_first_name_is_not_a_string() {
        rejects(
            validate_full_name_field_or_throw,
            json!({"firstName": {"invalid": "object"}}),
        );
    }
    #[test]
    fn full_name_throws_when_an_invalid_subfield_is_provided() {
        rejects(
            validate_full_name_field_or_throw,
            json!({"firstName": "John", "lastName": "Doe", "invalidSubField": "invalid"}),
        );
    }

    // ---- validate-address-field-or-throw.util.spec.ts: 15 cases ----------------------------------

    #[test]
    fn address_returns_null_when_value_is_null() {
        accepts(validate_address_field_or_throw, Value::Null);
    }
    #[test]
    fn address_valid_with_all_text_fields() {
        accepts(
            validate_address_field_or_throw,
            json!({"addressStreet1": "123 Main St", "addressStreet2": "Apt 4B", "addressCity": "New York",
                   "addressState": "NY", "addressPostcode": "10001", "addressCountry": "USA"}),
        );
    }
    #[test]
    fn address_valid_with_coordinates() {
        accepts(
            validate_address_field_or_throw,
            json!({"addressStreet1": "123 Main St", "addressCity": "New York", "addressLat": 40.7128, "addressLng": -74.006}),
        );
    }
    #[test]
    fn address_valid_with_null_subfields() {
        accepts(
            validate_address_field_or_throw,
            json!({"addressStreet1": "123 Main St", "addressStreet2": null, "addressCity": "New York",
                   "addressState": null, "addressPostcode": null, "addressCountry": null,
                   "addressLat": null, "addressLng": null}),
        );
    }
    #[test]
    fn address_throws_when_value_is_not_an_object() {
        rejects(validate_address_field_or_throw, json!("invalid"));
    }
    #[test]
    fn address_throws_when_value_is_an_array() {
        rejects(validate_address_field_or_throw, json!(["123 Main St"]));
    }
    #[test]
    fn address_throws_when_street1_is_not_a_string_or_number() {
        rejects(
            validate_address_field_or_throw,
            json!({"addressStreet1": {"invalid": "object"}}),
        );
    }
    #[test]
    fn address_throws_when_street2_is_not_a_string() {
        rejects(
            validate_address_field_or_throw,
            json!({"addressStreet2": 123}),
        );
    }
    #[test]
    fn address_throws_when_city_is_not_a_string() {
        rejects(
            validate_address_field_or_throw,
            json!({"addressCity": true}),
        );
    }
    #[test]
    fn address_throws_when_state_is_not_a_string() {
        rejects(
            validate_address_field_or_throw,
            json!({"addressState": ["NY"]}),
        );
    }
    #[test]
    fn address_throws_when_postcode_is_not_a_string() {
        rejects(
            validate_address_field_or_throw,
            json!({"addressPostcode": 10001}),
        );
    }
    #[test]
    fn address_throws_when_country_is_not_a_string() {
        rejects(
            validate_address_field_or_throw,
            json!({"addressCountry": {"code": "US"}}),
        );
    }
    #[test]
    fn address_throws_when_lat_is_not_a_number() {
        rejects(
            validate_address_field_or_throw,
            json!({"addressLat": "not a number"}),
        );
    }
    #[test]
    fn address_throws_when_lng_is_not_a_number() {
        rejects(
            validate_address_field_or_throw,
            json!({"addressLng": "not a number"}),
        );
    }
    #[test]
    fn address_throws_when_an_invalid_subfield_is_provided() {
        rejects(
            validate_address_field_or_throw,
            json!({"addressStreet1": "123 Main St", "invalidSubField": "invalid"}),
        );
    }

    // ---- validate-actor-field-or-throw.util.spec.ts: 8 cases -------------------------------------

    #[test]
    fn actor_returns_null_when_value_is_null() {
        accepts(validate_actor_field_or_throw, Value::Null);
    }
    #[test]
    fn actor_valid_with_source_and_context() {
        accepts(
            validate_actor_field_or_throw,
            json!({"source": "EMAIL", "context": {"userId": "123", "email": "test@example.com"}}),
        );
    }
    #[test]
    fn actor_accepts_empty_context_object() {
        accepts(
            validate_actor_field_or_throw,
            json!({"source": "EMAIL", "context": {}}),
        );
    }
    #[test]
    fn actor_throws_when_value_is_undefined() {
        let error =
            validate_actor_field_or_throw(JsValue::Undefined, "testField").expect_err("rejected");
        assert_eq!(*error.code(), CODE);
    }
    #[test]
    fn actor_throws_when_value_is_a_string() {
        rejects(validate_actor_field_or_throw, json!("invalid"));
    }
    #[test]
    fn actor_throws_when_source_is_invalid() {
        rejects(
            validate_actor_field_or_throw,
            json!({"source": "INVALID_SOURCE", "context": {}}),
        );
    }
    #[test]
    fn actor_throws_when_context_is_a_string() {
        rejects(
            validate_actor_field_or_throw,
            json!({"source": "EMAIL", "context": "invalid"}),
        );
    }
    #[test]
    fn actor_throws_when_actor_has_invalid_subfield() {
        rejects(
            validate_actor_field_or_throw,
            json!({"source": "EMAIL", "context": {}, "invalidField": "invalid"}),
        );
    }

    // ---- validate-currency-field-or-throw.util.spec.ts: 8 `it` + 1 `it.each` table of 3 rows = 11 cases ----

    #[test]
    fn currency_returns_null_when_value_is_null() {
        accepts(validate_currency_field_or_throw, Value::Null);
    }
    #[test]
    fn currency_returns_object_when_both_are_valid() {
        accepts(
            validate_currency_field_or_throw,
            json!({"amountMicros": 1000000, "currencyCode": "USD"}),
        );
    }
    #[test]
    fn currency_returns_object_when_only_amount_micros_is_provided() {
        accepts(
            validate_currency_field_or_throw,
            json!({"amountMicros": 5000000}),
        );
    }
    #[test]
    fn currency_accepts_a_null_or_empty_currency_code() {
        accepts(
            validate_currency_field_or_throw,
            json!({"currencyCode": null}),
        );
        accepts(
            validate_currency_field_or_throw,
            json!({"currencyCode": ""}),
        );
    }
    #[test]
    fn currency_throws_when_currency_code_is_xyz_usd_lowercase_or_to_string() {
        for currency_code in ["XYZ", "usd", "toString"] {
            let error = rejects(
                validate_currency_field_or_throw,
                json!({"amountMicros": 1000000, "currencyCode": currency_code}),
            );
            assert_eq!(
                error.message(),
                format!(
                    "Invalid currency code \"{currency_code}\" for currency field \"testField\""
                )
            );
        }
    }
    #[test]
    fn currency_throws_when_value_is_not_an_object() {
        rejects(validate_currency_field_or_throw, json!("not an object"));
    }
    #[test]
    fn currency_throws_when_amount_micros_is_not_numeric() {
        rejects(
            validate_currency_field_or_throw,
            json!({"amountMicros": "not a number", "currencyCode": "USD"}),
        );
    }
    #[test]
    fn currency_throws_when_currency_code_is_not_a_string() {
        rejects(
            validate_currency_field_or_throw,
            json!({"amountMicros": 1000000, "currencyCode": 123}),
        );
    }
    #[test]
    fn currency_throws_when_an_invalid_subfield_is_present() {
        rejects(
            validate_currency_field_or_throw,
            json!({"amountMicros": 1000000, "currencyCode": "USD", "invalidField": "invalid"}),
        );
    }

    // ---- validate-emails-field-or-throw.util.spec.ts: 12 cases -----------------------------------

    #[test]
    fn emails_returns_null_when_value_is_null() {
        accepts(validate_emails_field_or_throw, Value::Null);
    }
    #[test]
    fn emails_valid_when_all_fields_are_valid() {
        accepts(
            validate_emails_field_or_throw,
            json!({"primaryEmail": "primary@example.com",
                   "additionalEmails": ["secondary1@example.com", "secondary2@example.com"]}),
        );
    }
    #[test]
    fn emails_valid_when_only_primary_email_is_provided() {
        accepts(
            validate_emails_field_or_throw,
            json!({"primaryEmail": "primary@example.com"}),
        );
    }
    #[test]
    fn emails_accepts_empty_additional_emails_array() {
        accepts(
            validate_emails_field_or_throw,
            json!({"primaryEmail": "primary@example.com", "additionalEmails": []}),
        );
    }
    #[test]
    fn emails_throws_when_value_is_not_an_object() {
        rejects(validate_emails_field_or_throw, json!("not an object"));
    }
    #[test]
    fn emails_throws_when_value_is_undefined() {
        let error =
            validate_emails_field_or_throw(JsValue::Undefined, "testField").expect_err("rejected");
        assert_eq!(*error.code(), CODE);
    }
    #[test]
    fn emails_throws_when_primary_email_is_not_a_string() {
        rejects(
            validate_emails_field_or_throw,
            json!({"primaryEmail": 12345}),
        );
    }
    #[test]
    fn emails_throws_when_additional_emails_is_not_an_array() {
        rejects(
            validate_emails_field_or_throw,
            json!({"additionalEmails": {"key": "not an array"}}),
        );
    }
    #[test]
    fn emails_throws_when_invalid_subfields_are_present() {
        rejects(
            validate_emails_field_or_throw,
            json!({"primaryEmail": "primary@example.com", "invalidField1": "invalid", "invalidField2": "invalid"}),
        );
    }
    #[test]
    fn emails_throws_when_additional_emails_is_an_invalid_string() {
        rejects(
            validate_emails_field_or_throw,
            json!({"additionalEmails": "ADDITIONALexample.com"}),
        );
    }
    #[test]
    fn emails_throws_when_primary_is_invalid_but_additional_are_valid() {
        rejects(
            validate_emails_field_or_throw,
            json!({"primaryEmail": "Primaryexample.com", "additionalEmails": ["additional@example.com"]}),
        );
    }
    #[test]
    fn emails_throws_when_one_of_additional_emails_is_invalid() {
        rejects(
            validate_emails_field_or_throw,
            json!({"additionalEmails": ["Additional1example.com", "additional2@example.com"]}),
        );
    }

    // ---- validate-phones-field-or-throw.util.spec.ts: 9 cases ------------------------------------

    #[test]
    fn phones_returns_null_when_value_is_null() {
        accepts(validate_phones_field_or_throw, Value::Null);
    }
    #[test]
    fn phones_valid_when_all_fields_are_valid() {
        accepts(
            validate_phones_field_or_throw,
            json!({"primaryPhoneNumber": "+1234567890", "primaryPhoneCountryCode": "US",
                   "primaryPhoneCallingCode": "+1", "additionalPhones": null}),
        );
    }
    #[test]
    fn phones_valid_when_only_primary_phone_number_is_provided() {
        accepts(
            validate_phones_field_or_throw,
            json!({"primaryPhoneNumber": "+1234567890"}),
        );
    }
    #[test]
    fn phones_throws_when_value_is_not_an_object() {
        rejects(validate_phones_field_or_throw, json!("not an object"));
    }
    #[test]
    fn phones_throws_when_value_is_undefined() {
        let error =
            validate_phones_field_or_throw(JsValue::Undefined, "testField").expect_err("rejected");
        assert_eq!(*error.code(), CODE);
    }
    #[test]
    fn phones_throws_when_primary_phone_number_is_not_a_string() {
        rejects(
            validate_phones_field_or_throw,
            json!({"primaryPhoneNumber": 123456}),
        );
    }
    #[test]
    fn phones_throws_when_primary_phone_country_code_is_not_a_string() {
        rejects(
            validate_phones_field_or_throw,
            json!({"primaryPhoneCountryCode": 123}),
        );
    }
    #[test]
    fn phones_throws_when_primary_phone_calling_code_is_not_a_string() {
        rejects(
            validate_phones_field_or_throw,
            json!({"primaryPhoneCallingCode": 1}),
        );
    }
    #[test]
    fn phones_throws_when_an_invalid_subfield_is_present() {
        // `.toThrow('Invalid subfield invalidField for phones field "testField"')`: a substring match
        let error = rejects(
            validate_phones_field_or_throw,
            json!({"primaryPhoneNumber": "+1234567890", "invalidField": "invalid"}),
        );
        assert!(error
            .message()
            .contains("Invalid subfield invalidField for phones field \"testField\""));
    }

    // ---- own tests -------------------------------------------------------------------------------

    /// Each file spells out the sub-fields it accepts; they are checked against the composite
    /// type table (`composite_type_definitions`, Q-004) by probing the validators with `{name: null}`.
    /// Finding: the accepted names equal ALL names of the table, not only the non-hidden ones: the
    /// ACTOR validator also accepts `name` and `workspaceMemberId`, which the table marks hidden
    /// from input (`hidden: 'input'`). Every other composite accepts exactly its non-hidden names.
    #[test]
    fn accepted_subfields_equal_the_composite_table_names() {
        use crate::composite_type_definitions::{composite_type_definition, CompositeHidden};
        use crm_core::metadata::FieldType;

        let validators: [(FieldType, Validator); 6] = [
            (FieldType::FullName, validate_full_name_field_or_throw),
            (FieldType::Address, validate_address_field_or_throw),
            (FieldType::Actor, validate_actor_field_or_throw),
            (FieldType::Currency, validate_currency_field_or_throw),
            (FieldType::Emails, validate_emails_field_or_throw),
            (FieldType::Phones, validate_phones_field_or_throw),
        ];
        for (field_type, validator) in validators {
            let definition = composite_type_definition(&field_type).expect("composite type");
            let accepted_of = |name: &str| {
                let probe = json!({ name: null });
                match validator(JsValue::from(&probe), "f") {
                    Ok(_) => true,
                    Err(error) => !error.message().starts_with("Invalid subfield"),
                }
            };
            // every table name is accepted
            for property in definition.properties {
                assert!(
                    accepted_of(property.name),
                    "{field_type:?}.{}",
                    property.name
                );
            }
            // and the accepted-but-hidden names are exactly the two of ACTOR
            let hidden_but_accepted: Vec<&str> = definition
                .properties
                .iter()
                .filter(|property| property.hidden != CompositeHidden::NotHidden)
                .map(|property| property.name)
                .collect();
            let expected: &[&str] = if field_type == FieldType::Actor {
                &["workspaceMemberId", "name"]
            } else {
                &[]
            };
            assert_eq!(hidden_but_accepted, expected, "{field_type:?}");
            // and a name outside the table is not accepted
            assert!(!accepted_of("notInTheTable"), "{field_type:?}");
        }
    }

    #[test]
    fn string_and_array_values_go_through_object_entries() {
        // a JSON-parsable string is an object-ish value for the raw-JSON check; its entries are
        // '0', '1', ...: the first is not a sub-field name
        let error = rejects(
            validate_full_name_field_or_throw,
            json!("{\"firstName\":\"a\"}"),
        );
        assert_eq!(
            error.message(),
            "Invalid subfield 0 for full name field \"testField\". Expected an object with sub-fields: firstName, lastName."
        );
        let error = rejects(validate_full_name_field_or_throw, json!(["John"]));
        assert_eq!(
            error.message(),
            "Invalid subfield 0 for full name field \"testField\". Expected an object with sub-fields: firstName, lastName."
        );
        accepts(validate_full_name_field_or_throw, json!([]));
    }

    #[test]
    fn integer_like_keys_are_entered_first() {
        // JS orders 0 and 1 before 'firstName': the bad subfield reported is the numeric one
        let mut map = serde_json::Map::new();
        map.insert("firstName".into(), json!(5));
        map.insert("1".into(), json!("x"));
        let value = Value::Object(map);
        let error = validate_full_name_field_or_throw(JsValue::from(&value), "testField")
            .expect_err("rejected");
        assert_eq!(
            error.message(),
            "Invalid subfield 1 for full name field \"testField\". Expected an object with sub-fields: firstName, lastName."
        );
    }

    #[test]
    fn additional_emails_array_checks_items_in_order() {
        // the first item is not a string: the primary-e-mail message, not the array message
        let error = validate_emails_additional_emails_subfield_or_throw(
            JsValue::from(&json!([5, null])),
            "f",
        )
        .expect_err("rejected");
        assert_eq!(
            error.message(),
            "Invalid string value 5 for email field \"f\""
        );
        // a null item first: `some` stops there, the array message
        let error = validate_emails_additional_emails_subfield_or_throw(
            JsValue::from(&json!([null, 5])),
            "f",
        )
        .expect_err("rejected");
        assert_eq!(
            error.message(),
            "Invalid value [ null, 5 ] for field \"f - Array values need to be string\""
        );
    }

    #[test]
    fn golden_validate_composite_fields() {
        use crate::golden::{self, clean, js_value_of, tag, Outcome};

        let golden = golden::load(include_str!(
            "../../../contract/js-golden/validate-composite-fields.json"
        ));
        let stats = golden::replay("validate-composite-fields", &golden, |row| {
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
            let name = row
                .input
                .get("fieldName")
                .and_then(|n| n.as_str())
                .unwrap_or("testField");
            let result = match row.function.as_deref().unwrap_or_default() {
                "validateFullNameFieldOrThrow" => validate_full_name_field_or_throw(value, name),
                "validateAddressFieldOrThrow" => validate_address_field_or_throw(value, name),
                "validateActorFieldOrThrow" => validate_actor_field_or_throw(value, name),
                "validateCurrencyFieldOrThrow" => validate_currency_field_or_throw(value, name),
                "validateEmailsFieldOrThrow" => validate_emails_field_or_throw(value, name),
                "validatePhonesFieldOrThrow" => validate_phones_field_or_throw(value, name),
                "validateEmailsPrimaryEmailSubfieldOrThrow" => {
                    validate_emails_primary_email_subfield_or_throw(value, name)
                }
                "validateEmailsAdditionalEmailsSubfieldOrThrow" => {
                    validate_emails_additional_emails_subfield_or_throw(value, name)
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
        assert_eq!(stats.replayed, GOLDEN_ROWS - GOLDEN_NOT_EXPRESSIBLE);
        assert_eq!(stats.not_expressible, GOLDEN_NOT_EXPRESSIBLE);
    }

    const GOLDEN_ROWS: usize = 2078;
    const GOLDEN_NOT_EXPRESSIBLE: usize = 6;
}
