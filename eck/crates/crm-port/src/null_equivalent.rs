//! Q-005 `null_equivalent`: which values count as empty per field type.
//!
//! Ports, file by file (all under
//! `packages/twenty-server/src/engine/record-filter/`):
//!
//! - `constants/null-equivalent-values.constant.ts` -> the
//!   [`NullEquivalent`] enum, its Postgres literals and
//!   [`default_composite_field_null_equivalent_value`]
//! - `utils/is-null-equivalent-text-field-value.util.ts` ->
//!   [`is_null_equivalent_text_field_value`]
//! - `utils/is-null-equivalent-array-field-value.util.ts` ->
//!   [`is_null_equivalent_array_field_value`]
//! - `utils/is-null-equivalent-raw-json-field-value.util.ts` ->
//!   [`is_null_equivalent_raw_json_field_value`]
//! - `utils/find-postgres-default-null-equivalent-value.util.ts` ->
//!   [`find_postgres_default_null_equivalent_value`]
//!
//! Upstream distinguishes `undefined` (key absent) from `null`; the
//! predicates take `Option<&Value>` where `None` is `undefined` and
//! `Some(Value::Null)` is `null`, per the queue conventions.

use crate::shared_basics::is_empty_object;
use crm_core::metadata::FieldType;
use serde_json::{json, Value};

/// A Postgres default a null-equivalent filter value maps to. The literals
/// upstream stores are `''` and `'{}'`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum NullEquivalent {
    /// `POSTGRES_DEFAULT_TEXT_FIELD_NULL_EQUIVALENT_VALUE`.
    EmptyText,
    /// `POSTGRES_DEFAULT_ARRAY_FIELD_NULL_EQUIVALENT_VALUE`.
    EmptyArray,
}

impl NullEquivalent {
    /// The exact Postgres literal of this default.
    pub const fn postgres_literal(self) -> &'static str {
        match self {
            NullEquivalent::EmptyText => "",
            NullEquivalent::EmptyArray => "{}",
        }
    }
}

/// `isNullEquivalentTextFieldValue`: null or the empty string.
pub fn is_null_equivalent_text_field_value(value: Option<&Value>) -> bool {
    match value {
        None => false,
        Some(Value::Null) => true,
        Some(Value::String(text)) => text.is_empty(),
        _ => false,
    }
}

/// `isNullEquivalentArrayFieldValue`: null or an empty array.
pub fn is_null_equivalent_array_field_value(value: Option<&Value>) -> bool {
    match value {
        None => false,
        Some(Value::Null) => true,
        Some(Value::Array(items)) => items.is_empty(),
        _ => false,
    }
}

/// `isNullEquivalentRawJsonFieldValue`: null or an empty object (an empty
/// array counts, as upstream's `isEmptyObject` sees no enumerable keys).
pub fn is_null_equivalent_raw_json_field_value(value: Option<&Value>) -> bool {
    match value {
        None => false,
        Some(Value::Null) => true,
        Some(value) => is_empty_object(Some(value)),
    }
}

fn is_null_word(value: Option<&Value>) -> bool {
    matches!(value, Some(Value::String(text)) if text == "NULL")
}

fn text_default_or_none(value: Option<&Value>) -> Option<NullEquivalent> {
    if is_null_equivalent_text_field_value(value) || is_null_word(value) {
        Some(NullEquivalent::EmptyText)
    } else {
        None
    }
}

fn array_default_or_none(value: Option<&Value>) -> Option<NullEquivalent> {
    if is_null_equivalent_array_field_value(value) || is_null_word(value) {
        Some(NullEquivalent::EmptyArray)
    } else {
        None
    }
}

/// `findPostgresDefaultNullEquivalentValue`: the Postgres default for a
/// value that is itself empty-equivalent (or the string `'NULL'`), for the
/// sub-fields that read back a default when NULL. `key` is `None` for a
/// plain field (upstream's `undefined`).
pub fn find_postgres_default_null_equivalent_value(
    value: Option<&Value>,
    field_metadata_type: &FieldType,
    key: Option<&str>,
) -> Option<NullEquivalent> {
    let key = key.unwrap_or("");
    match field_metadata_type {
        FieldType::Text => text_default_or_none(value),
        FieldType::MultiSelect | FieldType::Array => array_default_or_none(value),
        FieldType::Actor => match key {
            "name" => text_default_or_none(value),
            _ => None,
        },
        FieldType::Address => match key {
            "addressStreet1" | "addressStreet2" | "addressCity" | "addressState"
            | "addressPostcode" | "addressCountry" => text_default_or_none(value),
            _ => None,
        },
        FieldType::Emails => match key {
            "primaryEmail" => text_default_or_none(value),
            "additionalEmails" => array_default_or_none(value),
            _ => None,
        },
        FieldType::Links => match key {
            "primaryLinkUrl" | "primaryLinkLabel" => text_default_or_none(value),
            "secondaryLinks" => array_default_or_none(value),
            _ => None,
        },
        FieldType::Phones => match key {
            "primaryPhoneNumber" | "primaryPhoneCountryCode" | "primaryPhoneCallingCode" => {
                text_default_or_none(value)
            }
            "additionalPhones" => array_default_or_none(value),
            _ => None,
        },
        FieldType::RichText => match key {
            "markdown" => text_default_or_none(value),
            _ => None,
        },
        FieldType::FullName => match key {
            "firstName" | "lastName" => text_default_or_none(value),
            _ => None,
        },
        _ => None,
    }
}

/// `DEFAULT_COMPOSITE_FIELDS_NULL_EQUIVALENT_VALUE`: the values a
/// composite's sub-fields read back as when NULL, in the key order of the
/// upstream constant. `None` for CURRENCY and every non-composite type.
pub fn default_composite_field_null_equivalent_value(
    field_metadata_type: &FieldType,
) -> Option<Value> {
    let text = || Value::String(String::new());
    let array = || Value::Array(Vec::new());
    match field_metadata_type {
        FieldType::Address => Some(json!({
            "addressStreet1": text(),
            "addressStreet2": text(),
            "addressCity": text(),
            "addressState": text(),
            "addressCountry": text(),
            "addressPostcode": text(),
        })),
        FieldType::Emails => Some(json!({
            "primaryEmail": text(),
            "additionalEmails": array(),
        })),
        FieldType::Links => Some(json!({
            "primaryLinkUrl": text(),
            "primaryLinkLabel": text(),
            "secondaryLinks": array(),
        })),
        FieldType::Phones => Some(json!({
            "primaryPhoneNumber": text(),
            "primaryPhoneCountryCode": text(),
            "primaryPhoneCallingCode": text(),
            "additionalPhones": array(),
        })),
        FieldType::FullName => Some(json!({
            "firstName": text(),
            "lastName": text(),
        })),
        FieldType::Actor => Some(json!({
            "name": text(),
        })),
        FieldType::RichText => Some(json!({
            "markdown": text(),
        })),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // is-null-equivalent-text-field.util.spec.ts: all 4 cases.
    #[test]
    fn spec_text_field_null_equivalents() {
        assert!(is_null_equivalent_text_field_value(Some(&json!(""))));
        assert!(is_null_equivalent_text_field_value(Some(&Value::Null)));
    }

    #[test]
    fn spec_text_field_non_null_equivalents() {
        assert!(!is_null_equivalent_text_field_value(Some(&json!("hello"))));
        assert!(!is_null_equivalent_text_field_value(None));
    }

    // is-null-equivalent-array-field.util.spec.ts: all 6 cases.
    #[test]
    fn spec_array_field_null_equivalents() {
        assert!(is_null_equivalent_array_field_value(Some(&Value::Null)));
        assert!(is_null_equivalent_array_field_value(Some(&json!([]))));
    }

    #[test]
    fn spec_array_field_non_null_equivalents() {
        assert!(!is_null_equivalent_array_field_value(None));
        assert!(!is_null_equivalent_array_field_value(Some(&json!([
            "item"
        ]))));
        assert!(!is_null_equivalent_array_field_value(Some(&json!("hello"))));
        assert!(!is_null_equivalent_array_field_value(Some(&json!(""))));
    }

    // is-null-equivalent-raw-json-field.util.spec.ts: all 7 cases.
    #[test]
    fn spec_raw_json_field_null_equivalents() {
        assert!(is_null_equivalent_raw_json_field_value(Some(&Value::Null)));
        assert!(is_null_equivalent_raw_json_field_value(Some(&json!({}))));
        assert!(is_null_equivalent_raw_json_field_value(Some(&json!([]))));
    }

    #[test]
    fn spec_raw_json_field_non_null_equivalents() {
        assert!(!is_null_equivalent_raw_json_field_value(None));
        assert!(!is_null_equivalent_raw_json_field_value(Some(
            &json!({"key": "value"})
        )));
        assert!(!is_null_equivalent_raw_json_field_value(Some(&json!(
            "hello"
        ))));
        assert!(!is_null_equivalent_raw_json_field_value(Some(&json!(""))));
    }

    // find-postgres-default-null-equivalent-value.util.spec.ts, TEXT: all
    // 4 cases.
    #[test]
    fn spec_find_text_type() {
        assert_eq!(
            find_postgres_default_null_equivalent_value(Some(&Value::Null), &FieldType::Text, None),
            Some(NullEquivalent::EmptyText)
        );
        assert_eq!(
            find_postgres_default_null_equivalent_value(Some(&json!("")), &FieldType::Text, None),
            Some(NullEquivalent::EmptyText)
        );
        assert_eq!(
            find_postgres_default_null_equivalent_value(
                Some(&json!("NULL")),
                &FieldType::Text,
                None
            ),
            Some(NullEquivalent::EmptyText)
        );
        assert_eq!(
            find_postgres_default_null_equivalent_value(
                Some(&json!("value")),
                &FieldType::Text,
                None
            ),
            None
        );
    }

    // spec, ARRAY: all 3 cases.
    #[test]
    fn spec_find_array_type() {
        assert_eq!(
            find_postgres_default_null_equivalent_value(
                Some(&Value::Null),
                &FieldType::Array,
                None
            ),
            Some(NullEquivalent::EmptyArray)
        );
        assert_eq!(
            find_postgres_default_null_equivalent_value(Some(&json!([])), &FieldType::Array, None),
            Some(NullEquivalent::EmptyArray)
        );
        assert_eq!(
            find_postgres_default_null_equivalent_value(
                Some(&json!("NULL")),
                &FieldType::Array,
                None
            ),
            Some(NullEquivalent::EmptyArray)
        );
    }

    // spec, ACTOR: both cases.
    #[test]
    fn spec_find_actor() {
        assert_eq!(
            find_postgres_default_null_equivalent_value(
                Some(&json!("")),
                &FieldType::Actor,
                Some("name")
            ),
            Some(NullEquivalent::EmptyText)
        );
        assert_eq!(
            find_postgres_default_null_equivalent_value(
                Some(&json!({})),
                &FieldType::Actor,
                Some("context")
            ),
            None
        );
    }

    // spec, ADDRESS: the it.each table (6 keys).
    #[test]
    fn spec_find_address_keys() {
        for key in [
            "addressStreet1",
            "addressStreet2",
            "addressCity",
            "addressState",
            "addressPostcode",
            "addressCountry",
        ] {
            assert_eq!(
                find_postgres_default_null_equivalent_value(
                    Some(&json!("")),
                    &FieldType::Address,
                    Some(key)
                ),
                Some(NullEquivalent::EmptyText),
                "key {key}"
            );
        }
    }

    // spec, EMAILS: both cases.
    #[test]
    fn spec_find_emails() {
        assert_eq!(
            find_postgres_default_null_equivalent_value(
                Some(&json!("")),
                &FieldType::Emails,
                Some("primaryEmail")
            ),
            Some(NullEquivalent::EmptyText)
        );
        assert_eq!(
            find_postgres_default_null_equivalent_value(
                Some(&json!([])),
                &FieldType::Emails,
                Some("additionalEmails")
            ),
            Some(NullEquivalent::EmptyArray)
        );
    }

    // spec, LINKS: both cases.
    #[test]
    fn spec_find_links() {
        assert_eq!(
            find_postgres_default_null_equivalent_value(
                Some(&json!("")),
                &FieldType::Links,
                Some("primaryLinkUrl")
            ),
            Some(NullEquivalent::EmptyText)
        );
        assert_eq!(
            find_postgres_default_null_equivalent_value(
                Some(&json!([])),
                &FieldType::Links,
                Some("secondaryLinks")
            ),
            Some(NullEquivalent::EmptyArray)
        );
    }

    // spec, PHONES: both cases.
    #[test]
    fn spec_find_phones() {
        assert_eq!(
            find_postgres_default_null_equivalent_value(
                Some(&json!("")),
                &FieldType::Phones,
                Some("primaryPhoneNumber")
            ),
            Some(NullEquivalent::EmptyText)
        );
        assert_eq!(
            find_postgres_default_null_equivalent_value(
                Some(&json!([])),
                &FieldType::Phones,
                Some("additionalPhones")
            ),
            Some(NullEquivalent::EmptyArray)
        );
    }

    // spec, RICH_TEXT: both cases.
    #[test]
    fn spec_find_rich_text() {
        assert_eq!(
            find_postgres_default_null_equivalent_value(
                Some(&json!({})),
                &FieldType::RichText,
                Some("blocknote")
            ),
            None
        );
        assert_eq!(
            find_postgres_default_null_equivalent_value(
                Some(&json!("")),
                &FieldType::RichText,
                Some("markdown")
            ),
            Some(NullEquivalent::EmptyText)
        );
    }

    // spec, FULL_NAME: the it.each table (2 keys).
    #[test]
    fn spec_find_full_name_keys() {
        for key in ["firstName", "lastName"] {
            assert_eq!(
                find_postgres_default_null_equivalent_value(
                    Some(&json!("")),
                    &FieldType::FullName,
                    Some(key)
                ),
                Some(NullEquivalent::EmptyText),
                "key {key}"
            );
        }
    }

    // The two outer its of the spec file.
    #[test]
    fn spec_find_returns_none_for_unknown_type_and_key() {
        assert_eq!(
            find_postgres_default_null_equivalent_value(
                Some(&Value::Null),
                &FieldType::Unknown("UNKNOWN".to_string()),
                None
            ),
            None
        );
        assert_eq!(
            find_postgres_default_null_equivalent_value(
                Some(&json!("")),
                &FieldType::Actor,
                Some("unknown")
            ),
            None
        );
    }

    // The constants table, from null-equivalent-values.constant.ts: the
    // exact keys and their values, in upstream order (an empty array for
    // additional*/secondary*, empty text for the rest), CURRENCY absent.
    #[test]
    fn default_composite_null_equivalents_match_the_constant() {
        assert_eq!(
            default_composite_field_null_equivalent_value(&FieldType::Address),
            Some(json!({
                "addressStreet1": "",
                "addressStreet2": "",
                "addressCity": "",
                "addressState": "",
                "addressCountry": "",
                "addressPostcode": "",
            }))
        );
        assert_eq!(
            default_composite_field_null_equivalent_value(&FieldType::Emails),
            Some(json!({
                "primaryEmail": "",
                "additionalEmails": [],
            }))
        );
        assert_eq!(
            default_composite_field_null_equivalent_value(&FieldType::Links),
            Some(json!({
                "primaryLinkUrl": "",
                "primaryLinkLabel": "",
                "secondaryLinks": [],
            }))
        );
        assert_eq!(
            default_composite_field_null_equivalent_value(&FieldType::Phones),
            Some(json!({
                "primaryPhoneNumber": "",
                "primaryPhoneCountryCode": "",
                "primaryPhoneCallingCode": "",
                "additionalPhones": [],
            }))
        );
        assert_eq!(
            default_composite_field_null_equivalent_value(&FieldType::FullName),
            Some(json!({
                "firstName": "",
                "lastName": "",
            }))
        );
        assert_eq!(
            default_composite_field_null_equivalent_value(&FieldType::Actor),
            Some(json!({
                "name": "",
            }))
        );
        assert_eq!(
            default_composite_field_null_equivalent_value(&FieldType::RichText),
            Some(json!({
                "markdown": "",
            }))
        );
        assert_eq!(
            default_composite_field_null_equivalent_value(&FieldType::Currency),
            None
        );
        assert_eq!(
            default_composite_field_null_equivalent_value(&FieldType::Text),
            None
        );
    }

    #[test]
    fn postgres_literals_are_the_upstream_strings() {
        assert_eq!(NullEquivalent::EmptyText.postgres_literal(), "");
        assert_eq!(NullEquivalent::EmptyArray.postgres_literal(), "{}");
    }
}
