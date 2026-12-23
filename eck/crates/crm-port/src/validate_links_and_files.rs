//! Q-023 `validate_links_and_files`: the LINKS and FILES write-input validators and
//! `parseArrayOrJsonStringToArray`.
//!
//! Ports:
//! - `packages/twenty-server/src/engine/api/common/common-args-processors/data-arg-processor/validator-utils/validate-links-field-or-throw.util.ts`
//!   -> [`validate_links_field_or_throw`]
//! - `.../validator-utils/validate-files-field-or-throw.util.ts` -> [`validate_files_field_or_throw`]
//!   (with its zod schema `filesFieldSchema` = `z.array(z.object({fileId: z.uuidv4(), label: z.string()}).strict())`)
//! - `.../data-arg-processor/types/file-item.guard.ts`: `isFileOutputArray` is not called by either
//!   validator (it guards the READ side), so it is not ported.
//! - `packages/twenty-server/src/engine/api/graphql/graphql-query-runner/utils/parse-additional-items.util.ts`
//!   -> [`parse_array_or_json_string_to_array`]
//!
//! # zod is not behind a trait
//!
//! The issue texts of the one schema in play are ported by hand from zod 4.6.7
//! (`v4/locales/en.js`: `Invalid input: expected <type>, received <type>`, `Invalid UUID`,
//! `Unrecognized key(s): "a", "b"`; `v4/core/regexes.js` `uuid(4)`; `v4/core/util.js` `parsedType`)
//! and pinned by golden rows produced from the real validator (`validate-links-files.json`): issue
//! order is shape order (`fileId`, `label`), then the strict check's unrecognized keys, items in
//! array order, all issues collected (no early exit). Input classes outside the JSON domain
//! (`Date`, `Map`, `Set`, functions inside the array) cannot occur and are not covered.
//!
//! # A plain `TypeError` escapes (finding)
//!
//! In a domain-typed links field, `assertDomainOrThrow(link.url, ...)` reads `.url` of every parsed
//! secondary link: a `null` link makes upstream throw `TypeError: Cannot read properties of null
//! (reading 'url')`, NOT a `CommonQueryRunnerException`. [`LinksError::TypeError`] keeps that
//! (golden rows pin it); the caller above decides what to do with it.

use crate::js::{js_number_to_string, JsValue};
use crate::port_errors::{CommonQueryRunnerException, CommonQueryRunnerExceptionCode};
use crate::url_helpers::{is_valid_domain, UrlParser};
use crate::validate_composite_fields::walk_composite;
use crate::validate_simple_fields::{
    validate_raw_json_field_or_throw, validate_text_field_or_throw,
};
use crm_core::metadata::FieldType;
use serde_json::{Map, Value};

const CODE: CommonQueryRunnerExceptionCode = CommonQueryRunnerExceptionCode::InvalidArgsData;

/// `parseArrayOrJsonStringToArray`: an array as is, a string through `JSON.parse` (an array result
/// is returned, anything else and a parse error give `[]`), everything else `[]`.
/// (`serde_json` differs from `JSON.parse` in the declared classes of the `js.rs` header.)
pub fn parse_array_or_json_string_to_array(value: Option<&Value>) -> Vec<Value> {
    match value {
        Some(Value::Array(items)) => items.clone(),
        Some(Value::String(text)) => match serde_json::from_str::<Value>(text) {
            Ok(Value::Array(items)) => items,
            _ => Vec::new(),
        },
        _ => Vec::new(),
    }
}

/// What `validateLinksFieldOrThrow` can throw.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LinksError {
    /// A `CommonQueryRunnerException`.
    Exception(CommonQueryRunnerException),
    /// A plain JS `TypeError` (message only): a `null` secondary link in a domain-typed field.
    TypeError(String),
}

impl From<CommonQueryRunnerException> for LinksError {
    fn from(exception: CommonQueryRunnerException) -> Self {
        LinksError::Exception(exception)
    }
}

impl LinksError {
    pub fn message(&self) -> &str {
        match self {
            LinksError::Exception(exception) => exception.message(),
            LinksError::TypeError(message) => message,
        }
    }
}

/// `assertDomainOrThrow`: a non-empty string must be a valid domain; anything else passes.
fn assert_domain_or_throw(
    parser: &dyn UrlParser,
    value: Option<&Value>,
    field_name: &str,
) -> Result<(), LinksError> {
    // isNonEmptyString: a string of length above 0 (@sniptt/guards convenience.js:14)
    let Some(Value::String(text)) = value else {
        return Ok(());
    };
    if text.is_empty() {
        return Ok(());
    }
    if !is_valid_domain(parser, text) {
        return Err(CommonQueryRunnerException::new(
            format!(
                "\"{text}\" is not a domain name, for domain-typed links field \"{field_name}\""
            ),
            CODE,
            "Please enter a domain name, like twenty.com",
        )
        .into());
    }
    Ok(())
}

/// `validateLinksFieldOrThrow`: `primaryLinkUrl` / `primaryLinkLabel` (text), `secondaryLinks` (raw
/// JSON); for `links_variant == Some("domain")` every non-empty URL (primary and each secondary) must
/// be a valid domain. The ORIGINAL value is returned.
pub fn validate_links_field_or_throw(
    parser: &dyn UrlParser,
    value: JsValue<'_>,
    field_name: &str,
    links_variant: Option<&str>,
) -> Result<Value, LinksError> {
    let is_domain_field = links_variant == Some("domain");
    walk_composite(
        value,
        field_name,
        &FieldType::Links,
        "links",
        "Invalid value for links.",
        |sub_field, sub_value, dotted| -> Result<bool, LinksError> {
            match sub_field {
                "primaryLinkUrl" => {
                    validate_text_field_or_throw(JsValue::from(sub_value), dotted, CODE)?;
                    if is_domain_field {
                        assert_domain_or_throw(parser, Some(sub_value), dotted)?;
                    }
                    Ok(true)
                }
                "primaryLinkLabel" => {
                    validate_text_field_or_throw(JsValue::from(sub_value), dotted, CODE)?;
                    Ok(true)
                }
                "secondaryLinks" => {
                    validate_raw_json_field_or_throw(JsValue::from(sub_value), dotted, CODE)?;
                    if is_domain_field {
                        for link in parse_array_or_json_string_to_array(Some(sub_value)) {
                            // `link.url`: reading a property of null throws a TypeError; every
                            // other JSON value (a primitive, an array) just has no `url`
                            let url = match &link {
                                Value::Null => {
                                    return Err(LinksError::TypeError(
                                        "Cannot read properties of null (reading 'url')"
                                            .to_string(),
                                    ))
                                }
                                Value::Object(map) => map.get("url"),
                                _ => None,
                            };
                            assert_domain_or_throw(parser, url, dotted)?;
                        }
                    }
                    Ok(true)
                }
                _ => Ok(false),
            }
        },
    )
}

// ---------------------------------------------------------------------------------------------
// FILES
// ---------------------------------------------------------------------------------------------

/// `z.uuidv4()`: `^([0-9a-fA-F]{8}-[0-9a-fA-F]{4}-4[0-9a-fA-F]{3}-[89abAB][0-9a-fA-F]{3}-[0-9a-fA-F]{12})$`
/// (zod 4.6.7 `v4/core/regexes.js` `uuid(4)`; `$` without the `m` flag is the end of the string).
fn is_uuid_v4(text: &str) -> bool {
    let chars: Vec<char> = text.chars().collect();
    if chars.len() != 36 {
        return false;
    }
    chars.iter().enumerate().all(|(index, c)| match index {
        8 | 13 | 18 | 23 => *c == '-',
        14 => *c == '4',
        19 => matches!(c, '8' | '9' | 'a' | 'b' | 'A' | 'B'),
        _ => c.is_ascii_hexdigit(),
    })
}

/// zod's `received` text of an `invalid_type` issue (`locales/en.js` `getTypeName(parsedType(input),
/// input)`): `nan` shows as `NaN`, a non-finite number as `String(input)`.
fn received_name(value: &JsValue<'_>) -> String {
    match value {
        JsValue::Undefined => "undefined".to_string(),
        JsValue::Null => "null".to_string(),
        JsValue::Bool(_) => "boolean".to_string(),
        JsValue::Number(number) if number.is_nan() => "NaN".to_string(),
        JsValue::Number(number) if !number.is_finite() => js_number_to_string(*number),
        JsValue::Number(_) => "number".to_string(),
        JsValue::String(_) => "string".to_string(),
        JsValue::Array(_) => "array".to_string(),
        JsValue::Object(_) => "object".to_string(),
    }
}

fn invalid_type(expected: &str, input: &JsValue<'_>) -> String {
    format!(
        "Invalid input: expected {expected}, received {}",
        received_name(input)
    )
}

/// The `{ path, message }` of the zod issues of `filesFieldSchema`, in zod's order.
fn files_schema_issues(value: &JsValue<'_>) -> Vec<(String, String)> {
    let JsValue::Array(items) = value else {
        return vec![(String::new(), invalid_type("array", value))];
    };
    let mut issues = Vec::new();
    for (index, item) in items.iter().enumerate() {
        let Value::Object(map) = item else {
            issues.push((
                index.to_string(),
                invalid_type("object", &JsValue::from(item)),
            ));
            continue;
        };
        match map.get("fileId").map(JsValue::from) {
            Some(JsValue::String(text)) => {
                if !is_uuid_v4(text) {
                    issues.push((format!("{index}.fileId"), "Invalid UUID".to_string()));
                }
            }
            other => issues.push((
                format!("{index}.fileId"),
                invalid_type("string", &other.unwrap_or(JsValue::Undefined)),
            )),
        }
        match map.get("label").map(JsValue::from) {
            Some(JsValue::String(_)) => {}
            other => issues.push((
                format!("{index}.label"),
                invalid_type("string", &other.unwrap_or(JsValue::Undefined)),
            )),
        }
        // `.strict()`: the keys that are not in the shape, in `Object.keys` order
        let ordered =
            crate::js::js_order_own_keys(map.iter().map(|(k, v)| (k.clone(), v.clone())).collect());
        let unrecognized: Vec<String> = ordered
            .keys()
            .filter(|key| key.as_str() != "fileId" && key.as_str() != "label")
            .map(|key| format!("\"{key}\""))
            .collect();
        if !unrecognized.is_empty() {
            issues.push((
                index.to_string(),
                format!(
                    "Unrecognized key{}: {}",
                    if unrecognized.len() > 1 { "s" } else { "" },
                    unrecognized.join(", ")
                ),
            ));
        }
    }
    issues
}

/// `validateFilesFieldOrThrow`: null, or a JSON string / array of `{fileId: uuid v4, label: string}`
/// objects with no other keys, at most `max_number_of_values` of them (a number: the field's
/// `settings.maxNumberOfValues`, compared as JS does, so `NaN` never trips it). The result is the
/// parsed array with every item rebuilt in shape order (`fileId`, `label`) like zod's output.
pub fn validate_files_field_or_throw(
    value: JsValue<'_>,
    field_name: &str,
    max_number_of_values: f64,
) -> Result<Value, CommonQueryRunnerException> {
    if matches!(value, JsValue::Null) {
        return Ok(Value::Null);
    }

    let parsed_owned: Value;
    let parsed: JsValue<'_> = if let JsValue::String(text) = value {
        match serde_json::from_str::<Value>(text) {
            Ok(parsed_value) => {
                parsed_owned = parsed_value;
                JsValue::from(&parsed_owned)
            }
            Err(_) => {
                let inspected_value = value.inspect();
                let message = format!(
                    "Invalid value \"{inspected_value}\" for FILES field \"{field_name}\" - It should be an array of objects with \"fileId\" and \"label\" properties."
                );
                return Err(CommonQueryRunnerException::new(
                    message.clone(),
                    CODE,
                    message,
                ));
            }
        }
    } else {
        value
    };

    let issues = files_schema_issues(&parsed);
    if !issues.is_empty() {
        let inspected_value = parsed.inspect();
        let error_message = issues
            .iter()
            .map(|(path, message)| format!("{path}: {message}"))
            .collect::<Vec<_>>()
            .join(", ");
        return Err(CommonQueryRunnerException::new(
            format!(
                "Invalid value \"{inspected_value}\" for FILES field \"{field_name}\" - {error_message}"
            ),
            CODE,
            format!("Invalid value for FILES field \"{field_name}\" - {error_message}"),
        ));
    }

    let JsValue::Array(items) = parsed else {
        // unreachable: a non-array produced an issue above
        return Ok(Value::Null);
    };
    if (items.len() as f64) > max_number_of_values {
        let max = js_number_to_string(max_number_of_values);
        return Err(CommonQueryRunnerException::new(
            format!("Max number of files is {max} for field \"{field_name}\""),
            CODE,
            format!("Max number of files is {max} for field \"{field_name}\""),
        ));
    }
    Ok(Value::Array(
        items
            .iter()
            .map(|item| {
                let mut rebuilt = Map::new();
                if let Value::Object(map) = item {
                    for key in ["fileId", "label"] {
                        if let Some(entry) = map.get(key) {
                            rebuilt.insert(key.to_string(), entry.clone());
                        }
                    }
                }
                Value::Object(rebuilt)
            })
            .collect(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::url_helpers::DefaultUrlParser;
    use serde_json::json;

    const VALID: &str = "550e8400-e29b-41d4-a716-446655440000";

    fn links(value: &Value, field_name: &str, variant: Option<&str>) -> Result<Value, LinksError> {
        validate_links_field_or_throw(&DefaultUrlParser, JsValue::from(value), field_name, variant)
    }

    fn files(value: &Value) -> Result<Value, CommonQueryRunnerException> {
        validate_files_field_or_throw(JsValue::from(value), "testField", 10.0)
    }

    fn links_accepts(value: Value) {
        assert_eq!(links(&value, "testField", None).expect("accepted"), value);
    }

    fn links_rejects(value: Value) {
        match links(&value, "testField", None).expect_err("rejected") {
            LinksError::Exception(error) => assert_eq!(*error.code(), CODE),
            other => panic!("not a CommonQueryRunnerException: {other:?}"),
        }
    }

    fn domain(value: Value) -> Result<Value, LinksError> {
        links(&value, "domainName", Some("domain"))
    }

    // ---- validate-links-field-or-throw.util.spec.ts: 12 `it` + 4 + 6 table rows = 22 cases --------

    #[test]
    fn links_returns_null_when_value_is_null() {
        assert_eq!(links(&Value::Null, "testField", None).unwrap(), Value::Null);
    }
    #[test]
    fn links_returns_the_object_when_all_fields_are_valid() {
        links_accepts(json!({
            "primaryLinkUrl": "https://example.com",
            "primaryLinkLabel": "Example Website",
            "secondaryLinks": [{"url": "https://secondary.com", "label": "Secondary"}]
        }));
    }
    #[test]
    fn links_returns_the_object_when_only_primary_link_url_is_provided() {
        links_accepts(json!({"primaryLinkUrl": "https://example.com"}));
    }
    #[test]
    fn links_throws_when_value_is_not_an_object() {
        links_rejects(json!("not an object"));
    }
    #[test]
    fn links_throws_when_value_is_undefined() {
        match validate_links_field_or_throw(
            &DefaultUrlParser,
            JsValue::Undefined,
            "testField",
            None,
        )
        .expect_err("rejected")
        {
            LinksError::Exception(error) => assert_eq!(*error.code(), CODE),
            other => panic!("{other:?}"),
        }
    }
    #[test]
    fn links_throws_when_primary_link_url_is_not_a_string() {
        links_rejects(json!({"primaryLinkUrl": 12345}));
    }
    #[test]
    fn links_throws_when_primary_link_label_is_not_a_string() {
        links_rejects(json!({"primaryLinkLabel": ["not", "a", "string"]}));
    }
    #[test]
    fn links_throws_when_secondary_links_is_not_an_object_or_null() {
        links_rejects(json!({"secondaryLinks": "not an object"}));
    }
    #[test]
    fn links_throws_when_invalid_subfields_are_present() {
        links_rejects(json!({
            "primaryLinkUrl": "https://example.com",
            "invalidField1": "invalid",
            "invalidField2": "invalid"
        }));
    }
    #[test]
    fn domain_accepts_each_real_host() {
        for url in [
            "twenty.com",
            "https://www.twenty.com/careers?x=1",
            "münchen.de",
            "blog.twenty.com",
        ] {
            assert!(domain(json!({ "primaryLinkUrl": url })).is_ok(), "{url}");
        }
    }
    #[test]
    fn domain_rejects_what_is_not_a_domain() {
        for url in [
            "not a domain",
            "javascript:alert(1)",
            "twenty",
            "<script>",
            "localhost",
            "192.168.1.1",
        ] {
            match domain(json!({ "primaryLinkUrl": url })).expect_err(url) {
                LinksError::Exception(error) => {
                    assert_eq!(*error.code(), CODE);
                    assert_eq!(
                        error.message(),
                        format!(
                            "\"{url}\" is not a domain name, for domain-typed links field \"domainName.primaryLinkUrl\""
                        )
                    );
                }
                other => panic!("{other:?}"),
            }
        }
    }
    #[test]
    fn domain_rejects_a_secondary_link_that_is_not_a_domain() {
        assert!(matches!(
            domain(json!({
                "primaryLinkUrl": "twenty.com",
                "secondaryLinks": [{"url": "not a domain", "label": ""}]
            })),
            Err(LinksError::Exception(_))
        ));
    }
    #[test]
    fn domain_lets_an_empty_domain_through() {
        assert!(domain(json!({"primaryLinkUrl": ""})).is_ok());
    }
    #[test]
    fn url_typed_field_is_free_to_hold_any_url() {
        assert!(links(
            &json!({"primaryLinkUrl": "https://twenty.com/a/b?c=d"}),
            "website",
            Some("url")
        )
        .is_ok());
    }

    // ---- validate-files-field-or-throw.util.spec.ts: 16 cases ----------------------------------

    fn files_rejects(value: Value) -> CommonQueryRunnerException {
        let error = files(&value).expect_err("rejected");
        assert_eq!(*error.code(), CODE);
        error
    }

    #[test]
    fn files_returns_null_when_value_is_null() {
        assert_eq!(files(&Value::Null).unwrap(), Value::Null);
    }
    #[test]
    fn files_returns_the_array_when_value_is_valid() {
        let value = json!([
            {"fileId": "550e8400-e29b-41d4-a716-446655440000", "label": "Document 1"},
            {"fileId": "660e8400-e29b-41d4-a716-446655440001", "label": "Document 2"}
        ]);
        assert_eq!(files(&value).unwrap(), value);
    }
    #[test]
    fn files_returns_an_empty_array_when_value_is_an_empty_array() {
        assert_eq!(files(&json!([])).unwrap(), json!([]));
    }
    #[test]
    fn files_parses_a_valid_stringified_json_array() {
        let value = json!([{"fileId": VALID, "label": "Document 1"}]);
        let stringified = Value::String(value.to_string());
        assert_eq!(files(&stringified).unwrap(), value);
    }
    #[test]
    fn files_accepts_an_array_up_to_the_limit() {
        let value: Value = (0..10)
            .map(|i| json!({"fileId": format!("550e8400-e29b-41d4-a716-44665544000{i}"), "label": format!("Document {i}")}))
            .collect();
        assert_eq!(files(&value).unwrap(), value);
    }
    #[test]
    fn files_throws_for_an_invalid_json_string() {
        let error = files_rejects(json!("not valid json"));
        assert_eq!(
            error.message(),
            "Invalid value \"'not valid json'\" for FILES field \"testField\" - It should be an array of objects with \"fileId\" and \"label\" properties."
        );
    }
    #[test]
    fn files_throws_for_an_object_instead_of_an_array() {
        files_rejects(json!({"fileId": VALID, "label": "test"}));
    }
    #[test]
    fn files_throws_when_an_item_is_not_an_object() {
        files_rejects(json!(["not an object"]));
    }
    #[test]
    fn files_throws_when_an_item_is_null() {
        files_rejects(json!([null]));
    }
    #[test]
    fn files_throws_when_the_file_id_key_is_missing() {
        files_rejects(json!([{"label": "test"}]));
    }
    #[test]
    fn files_throws_when_the_label_key_is_missing() {
        files_rejects(json!([{"fileId": VALID}]));
    }
    #[test]
    fn files_throws_when_extra_keys_are_present() {
        files_rejects(json!([{"fileId": VALID, "label": "test", "extraKey": "invalid"}]));
    }
    #[test]
    fn files_throws_when_the_file_id_is_not_a_valid_uuid() {
        files_rejects(json!([{"fileId": "not-a-uuid", "label": "test"}]));
    }
    #[test]
    fn files_throws_when_the_file_id_is_not_a_string() {
        files_rejects(json!([{"fileId": 12345, "label": "test"}]));
    }
    #[test]
    fn files_throws_when_the_label_is_not_a_string() {
        files_rejects(json!([{"fileId": VALID, "label": 12345}]));
    }
    #[test]
    fn files_throws_when_the_number_of_files_exceeds_the_limit() {
        // 11 items, as the spec builds them: `...44665544000${index}` makes the tenth fileId one
        // character too long, so the schema (not the limit) is what rejects this spec input
        let value: Value = (0..11)
            .map(|i| json!({"fileId": format!("550e8400-e29b-41d4-a716-44665544000{i}"), "label": format!("Document {i}")}))
            .collect();
        let error = files_rejects(value);
        assert!(error.message().contains("10.fileId: Invalid UUID"));
        // and the limit itself, with valid ids
        let value: Value = (0..3)
            .map(|i| json!({"fileId": format!("550e8400-e29b-41d4-a716-44665544000{i}"), "label": "x"}))
            .collect();
        let error = validate_files_field_or_throw(JsValue::from(&value), "testField", 2.0)
            .expect_err("limit");
        assert_eq!(
            error.message(),
            "Max number of files is 2 for field \"testField\""
        );
    }

    // ---- own tests -------------------------------------------------------------------------------

    #[test]
    fn a_null_secondary_link_in_a_domain_field_is_a_type_error() {
        let error = domain(json!({"secondaryLinks": [null]})).expect_err("TypeError");
        assert_eq!(
            error,
            LinksError::TypeError("Cannot read properties of null (reading 'url')".to_string())
        );
        // the same field without the domain variant does not look at the links
        assert!(links(&json!({"secondaryLinks": [null]}), "f", Some("url")).is_ok());
    }

    #[test]
    fn parse_array_or_json_string_to_array_cases() {
        assert_eq!(
            parse_array_or_json_string_to_array(None),
            Vec::<Value>::new()
        );
        assert_eq!(
            parse_array_or_json_string_to_array(Some(&json!([1, 2]))),
            vec![json!(1), json!(2)]
        );
        assert_eq!(
            parse_array_or_json_string_to_array(Some(&json!("[1,2]"))),
            vec![json!(1), json!(2)]
        );
        for text in ["{}", "null", "not json", "", "5"] {
            assert!(
                parse_array_or_json_string_to_array(Some(&json!(text))).is_empty(),
                "{text}"
            );
        }
    }

    #[test]
    fn short_inputs_never_panic() {
        for text in ["", "5", "[", "[{", "{}", "[null]"] {
            let value = Value::String(text.to_string());
            let _ = files(&value);
            let _ = domain(json!({ "secondaryLinks": text }));
        }
        assert!(!is_uuid_v4(""));
        assert!(!is_uuid_v4("x"));
    }

    #[test]
    fn golden_validate_links_files() {
        use crate::golden::{self, as_f64_tagged, clean, js_value_of, tag, Outcome};

        let golden = golden::load(include_str!(
            "../../../contract/js-golden/validate-links-files.json"
        ));
        let stats = golden::replay("validate-links-files", &golden, |row| {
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
            let exception = |error: &CommonQueryRunnerException| Outcome::Throws {
                message: error.message().to_string(),
                code: Some(error.code().as_str().to_string()),
                user_friendly_message: Some(error.user_friendly_message().to_string()),
            };
            match row.function.as_deref().unwrap_or_default() {
                "validateLinksFieldOrThrow" => {
                    let variant = row.input.get("linksVariant").and_then(|v| v.as_str());
                    match validate_links_field_or_throw(&DefaultUrlParser, value, name, variant) {
                        Ok(result) => Outcome::Output(result),
                        Err(LinksError::Exception(error)) => exception(&error),
                        Err(LinksError::TypeError(message)) => Outcome::Throws {
                            message,
                            code: None,
                            user_friendly_message: None,
                        },
                    }
                }
                "validateFilesFieldOrThrow" => {
                    let max = row
                        .input
                        .get("settings")
                        .and_then(|s| s.get("maxNumberOfValues"))
                        .and_then(as_f64_tagged)
                        .unwrap_or(f64::NAN);
                    match validate_files_field_or_throw(value, name, max) {
                        Ok(result) => Outcome::Output(result),
                        Err(error) => exception(&error),
                    }
                }
                "parseArrayOrJsonStringToArray" => {
                    if tag(&raw).is_some() {
                        // undefined, NaN, Infinity, -0: not an array, not a string
                        return Outcome::Output(Value::Array(Vec::new()));
                    }
                    let input = match clean(&raw) {
                        Ok(cleaned) => cleaned,
                        Err(why) => return Outcome::Unsupported(why),
                    };
                    Outcome::Output(Value::Array(parse_array_or_json_string_to_array(
                        input.as_ref(),
                    )))
                }
                other => Outcome::Unsupported(format!("function {other:?}")),
            }
        });
        assert_eq!(stats.replayed, GOLDEN_ROWS - GOLDEN_NOT_EXPRESSIBLE);
        assert_eq!(stats.not_expressible, GOLDEN_NOT_EXPRESSIBLE);
    }

    const GOLDEN_ROWS: usize = 1149;
    const GOLDEN_NOT_EXPRESSIBLE: usize = 3;
}
