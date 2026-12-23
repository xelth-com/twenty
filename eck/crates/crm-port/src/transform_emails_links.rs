//! Q-025 `transform_emails_links`: the record transformers of the EMAILS and LINKS composite types.
//!
//! Ports, all under `packages/twenty-server/src/engine/core-modules/record-transformer/utils/`:
//! `transform-emails-value.util.ts` -> [`transform_emails_value`], `remove-empty-links.ts` ->
//! [`remove_empty_links`], `transform-links-value.util.ts` -> [`transform_links_value`]; and
//! `packages/twenty-shared/src/utils/parseJson.ts` -> [`parse_json`] (used by the links transformer),
//! plus [`json_stringify`], the `JSON.stringify` of a [`JsTree`] (numbers through `Number#toString`, keys
//! in JS own-key order, an `undefined` property dropped), which the transformers use to store lists as
//! strings byte for byte.
//!
//! Semantics worth knowing (each pinned by `transform-emails-links.json`, produced from the real code):
//! - `transformEmailsValue` uses class-validator's `isDefined` (`value != null`) and lets unparsable
//!   `additionalEmails` through unchanged (a `try { } catch { }` keeps the ORIGINAL value); items that are no
//!   text are dropped from the list. `additionalEmails` that is falsy is kept as it is; truthy but not a
//!   non-empty array after parsing becomes `null`. The keys of `categories` are lower-cased.
//! - `removeEmptyLinks` spreads `secondaryLinks ?? []` into an array literal: a string is spread into
//!   its characters (each dropped: `'x'.url` is undefined), a number, boolean or object is not
//!   iterable and throws `TypeError: (secondaryLinks ?? []) is not iterable` ([`LinksTransformError::TypeError`]).
//!   Items that are `null` are dropped; an item without a non-empty string `url` is dropped; a kept link
//!   is `{url, label}` where `label` may be `undefined` (and then vanishes from `JSON.stringify`).
//! - `transformLinksValue` returns `{...input, primaryLinkUrl, primaryLinkLabel, secondaryLinks}`: the
//!   spread keeps other keys of an object input; a string input spreads into index keys, an array into
//!   its indices, a number or boolean into nothing.
//! - `parseJson` is `JSON.parse('[' + rawJson + ']')[0]`: `'1,2'` gives `1`, `' '` gives `undefined`.
//!
//! Not covered: the declared `JSON.parse` versus `serde_json` classes (js.rs header), an astral character
//! in a string that is spread into object keys (JS would key by UTF-16 unit; here a lone surrogate is
//! replaced), and `toLowerCase` where Rust's and JS's Unicode tables could differ for code points
//! added after both tables froze (the golden rows hold the special cases: dotted capital I, final sigma,
//! eszett capital, Kelvin sign, titlecase digraphs).

use crate::js::{js_number_to_string, js_order_own_keys, js_truthy, JsValue};
use crate::js_inspect::JsTree;
use crate::port_errors::{RecordTransformerException, RecordTransformerExceptionCode};
use crate::url_helpers::{get_link_url_normalizer, is_valid_url, UrlParser};
use serde_json::Value;

// ---------------------------------------------------------------------------------------------
// JSON.stringify
// ---------------------------------------------------------------------------------------------

/// `JSON.stringify(value)` of a JS value: `None` is `undefined` (the whole value), non-finite numbers
/// are `null`, an `undefined` object property is dropped and an `undefined` array item is `null`.
pub fn json_stringify(tree: &JsTree) -> Option<String> {
    match tree {
        JsTree::Undefined => None,
        JsTree::Null => Some("null".to_string()),
        JsTree::Bool(boolean) => Some(boolean.to_string()),
        JsTree::Number(number) => Some(if number.is_finite() {
            js_number_to_string(*number)
        } else {
            "null".to_string()
        }),
        // serde_json escapes `"`, `\` and the C0 controls (`\b \f \n \r \t`, else `\u00xx` lowercase)
        // exactly like JSON.stringify, and leaves U+2028 / U+2029 / DEL alone like it
        JsTree::String(text) => serde_json::to_string(text).ok(),
        JsTree::Array(items) => Some(format!(
            "[{}]",
            items
                .iter()
                .map(|item| json_stringify(item).unwrap_or_else(|| "null".to_string()))
                .collect::<Vec<_>>()
                .join(",")
        )),
        JsTree::Object(entries) => Some(format!(
            "{{{}}}",
            entries
                .iter()
                .filter_map(|(key, value)| {
                    let text = json_stringify(value)?;
                    Some(format!("{}:{text}", serde_json::to_string(key).ok()?))
                })
                .collect::<Vec<_>>()
                .join(",")
        )),
    }
}

// ---------------------------------------------------------------------------------------------
// parseJson
// ---------------------------------------------------------------------------------------------

/// `parseJson(rawJson)` (`twenty-shared/src/utils/parseJson.ts`): `null` for `null`, `undefined`,
/// `''` and any parse error, else `JSON.parse('[' + rawJson + ']')[0]`. The result is `None` when that
/// array is empty (`' '`: `undefined`, which the types call `null`). `rawJson` is a string, boolean or
/// number upstream; other kinds (not allowed by its type) are `null` here.
pub fn parse_json(raw_json: JsValue<'_>) -> Option<Value> {
    let text = match raw_json {
        JsValue::String("") | JsValue::Null | JsValue::Undefined => return Some(Value::Null),
        JsValue::String(text) => text.to_string(),
        JsValue::Number(number) => js_number_to_string(number),
        JsValue::Bool(boolean) => boolean.to_string(),
        JsValue::Array(_) | JsValue::Object(_) => return Some(Value::Null),
    };
    match serde_json::from_str::<Value>(&format!("[{text}]")) {
        Ok(Value::Array(mut items)) => {
            if items.is_empty() {
                None
            } else {
                Some(items.swap_remove(0))
            }
        }
        _ => Some(Value::Null),
    }
}

// ---------------------------------------------------------------------------------------------
// transformEmailsValue
// ---------------------------------------------------------------------------------------------

/// The `additionalEmails` path of `transformEmailsValue`: `Err(())` is the swallowed exception (the
/// caller keeps the original value).
fn lower_case_additional_emails(additional_emails: &Value) -> Result<Value, ()> {
    // isString(additionalEmails) ? JSON.parse(additionalEmails) : additionalEmails
    let email_array: Value = match additional_emails {
        Value::String(text) => serde_json::from_str(text).map_err(|_| ())?,
        other => other.clone(),
    };
    // isNonEmptyArray(emails) ? JSON.stringify(emails.filter(isString).map(e => e.toLowerCase())) : null
    match email_array {
        Value::Array(items) if !items.is_empty() => {
            let lowered = items
                .iter()
                .filter_map(Value::as_str)
                .map(|email| JsTree::String(email.to_lowercase()))
                .collect();
            Ok(Value::String(
                json_stringify(&JsTree::Array(lowered)).unwrap_or_default(),
            ))
        }
        _ => Ok(Value::Null),
    }
}

/// The `categories` path of `transformEmailsValue`: the texts under lower-cased e-mails, `null` when none is left.
fn lower_case_categories(categories: &Value) -> Result<Value, ()> {
    let parsed: Value = match categories {
        Value::String(text) => serde_json::from_str(text).map_err(|_| ())?,
        other => other.clone(),
    };
    let Value::Object(by_email) = parsed else {
        return Ok(Value::Null);
    };
    let ordered = js_order_own_keys(by_email.into_iter().collect());
    let mut lowered: Vec<(String, JsTree)> = Vec::new();
    for (email, category) in &ordered {
        if let Some(category) = category.as_str().filter(|category| !category.is_empty()) {
            if !email.is_empty() {
                let category = JsTree::String(category.to_string());
                set_entry(&mut lowered, &email.to_lowercase(), category);
            }
        }
    }
    if lowered.is_empty() {
        return Ok(Value::Null);
    }
    Ok(Value::String(
        json_stringify(&JsTree::Object(lowered)).unwrap_or_default(),
    ))
}

/// `transformEmailsValue`: `value` untouched when it is not an object; otherwise
/// `{ primaryEmail, additionalEmails, categories }` (`categories` only when given) with the primary e-mail lower-cased (`null` unless it is a
/// non-empty string) and `additionalEmails` re-serialised as a lower-cased JSON string (see the module
/// doc). `None` is `undefined`.
pub fn transform_emails_value(value: Option<&Value>) -> JsTree {
    let Some(Value::Object(map)) = value else {
        return value.map_or(JsTree::Undefined, JsTree::from);
    };
    let property = |key: &str| map.get(key);
    let primary_email = match property("primaryEmail") {
        Some(Value::String(email)) if !email.is_empty() => JsTree::String(email.to_lowercase()),
        _ => JsTree::Null,
    };
    let mut additional_emails: Option<Value> = property("additionalEmails").cloned();
    if js_truthy(additional_emails.as_ref()) {
        if let Some(original) = &additional_emails {
            if let Ok(transformed) = lower_case_additional_emails(original) {
                additional_emails = Some(transformed);
            }
        }
    }
    let mut entries = vec![("primaryEmail".to_string(), primary_email)];
    if let Some(additional) = &additional_emails {
        entries.push(("additionalEmails".to_string(), JsTree::from(additional)));
    }
    if let Some(given) = property("categories") {
        let transformed = js_truthy(Some(given))
            .then(|| lower_case_categories(given).ok())
            .flatten();
        entries.push((
            "categories".to_string(),
            JsTree::from(transformed.as_ref().unwrap_or(given)),
        ));
    }
    JsTree::Object(entries)
}

// ---------------------------------------------------------------------------------------------
// removeEmptyLinks / transformLinksValue
// ---------------------------------------------------------------------------------------------

/// What `removeEmptyLinks` / `transformLinksValue` can throw.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LinksTransformError {
    /// `RecordTransformerException` (code INVALID_URL).
    Exception(RecordTransformerException),
    /// A plain `TypeError` (message only).
    TypeError(String),
}

impl LinksTransformError {
    pub fn message(&self) -> &str {
        match self {
            LinksTransformError::Exception(exception) => exception.message(),
            LinksTransformError::TypeError(message) => message,
        }
    }
}

/// A kept link: a non-empty `url` and a `label` that may be `undefined` (`None`).
#[derive(Debug, Clone, PartialEq)]
pub struct Link {
    pub url: String,
    pub label: Option<Value>,
}

/// The result of `removeEmptyLinks`.
#[derive(Debug, Clone, PartialEq)]
pub struct RemovedLinks {
    pub primary_link_url: Option<String>,
    /// `firstLink?.label ?? null`.
    pub primary_link_label: Value,
    pub secondary_links: Vec<Link>,
}

fn non_empty_string(value: Option<&Value>) -> Option<&str> {
    match value {
        Some(Value::String(text)) if !text.is_empty() => Some(text),
        _ => None,
    }
}

/// `removeEmptyLinks`: the primary link (when its url is a non-empty string) followed by the secondary
/// links, links without a non-empty string `url` dropped, every remaining url checked with `isValidUrl`
/// (the first invalid one throws INVALID_URL), the first link becoming the primary one. `None` is
/// `undefined`. See the module doc for the `secondaryLinks` kinds.
pub fn remove_empty_links(
    parser: &dyn UrlParser,
    primary_link_url: Option<&Value>,
    primary_link_label: Option<&Value>,
    secondary_links: Option<&Value>,
) -> Result<RemovedLinks, LinksTransformError> {
    let mut links: Vec<Link> = Vec::new();
    if let Some(url) = non_empty_string(primary_link_url) {
        links.push(Link {
            url: url.to_string(),
            label: primary_link_label.cloned(),
        });
    }
    match secondary_links {
        None | Some(Value::Null) => {}
        // a string is spread into its characters: none of them has a `url`
        Some(Value::String(_)) => {}
        Some(Value::Array(items)) => {
            for item in items {
                // `.filter(isDefined)` drops null; `link.url` of anything but an object is undefined
                let Value::Object(map) = item else { continue };
                if let Some(url) = non_empty_string(map.get("url")) {
                    links.push(Link {
                        url: url.to_string(),
                        label: map.get("label").cloned(),
                    });
                }
            }
        }
        Some(_) => {
            return Err(LinksTransformError::TypeError(
                "(secondaryLinks ?? []) is not iterable".to_string(),
            ))
        }
    }
    for link in &links {
        if !is_valid_url(parser, &link.url) {
            return Err(LinksTransformError::Exception(
                RecordTransformerException::new(
                    "The URL of the link is not valid",
                    RecordTransformerExceptionCode::InvalidUrl,
                ),
            ));
        }
    }
    let mut links = links.into_iter();
    let first = links.next();
    Ok(RemovedLinks {
        primary_link_url: first.as_ref().map(|link| link.url.clone()),
        primary_link_label: first
            .and_then(|link| link.label)
            .filter(|label| !label.is_null())
            .unwrap_or(Value::Null),
        secondary_links: links.collect(),
    })
}

/// The own enumerable properties `{...input}` copies, in JS order.
fn spread_entries(input: &Value) -> Vec<(String, JsTree)> {
    match input {
        Value::Object(map) => {
            let ordered =
                js_order_own_keys(map.iter().map(|(k, v)| (k.clone(), v.clone())).collect());
            ordered
                .iter()
                .map(|(key, value)| (key.clone(), JsTree::from(value)))
                .collect()
        }
        Value::Array(items) => items
            .iter()
            .enumerate()
            .map(|(index, item)| (index.to_string(), JsTree::from(item)))
            .collect(),
        // one key per UTF-16 unit (an astral character becomes two lone surrogates in JS; here
        // each unit is decoded lossily, see the module doc)
        Value::String(text) => text
            .encode_utf16()
            .enumerate()
            .map(|(index, unit)| {
                (
                    index.to_string(),
                    JsTree::String(String::from_utf16_lossy(&[unit])),
                )
            })
            .collect(),
        _ => Vec::new(),
    }
}

fn set_entry(entries: &mut Vec<(String, JsTree)>, key: &str, value: JsTree) {
    match entries.iter_mut().find(|(existing, _)| existing == key) {
        Some(slot) => slot.1 = value,
        None => entries.push((key.to_string(), value)),
    }
}

/// `transformLinksValue({ input, settings })`: `input` back when it is `null` / `undefined`, else
/// `{...input, primaryLinkUrl, primaryLinkLabel, secondaryLinks}` with the urls normalised for the
/// variant (`settings_type`, `Some("domain")` or anything else) and the secondary links stored as a
/// JSON string (`null` when none are left). `None` is `undefined`.
pub fn transform_links_value(
    parser: &dyn UrlParser,
    input: Option<&Value>,
    settings_type: Option<&str>,
) -> Result<JsTree, LinksTransformError> {
    let Some(input) = input else {
        return Ok(JsTree::Undefined);
    };
    if input.is_null() {
        return Ok(JsTree::Null);
    }
    let property = |key: &str| match input {
        Value::Object(map) => map.get(key),
        _ => None,
    };
    let primary_link_url_raw = property("primaryLinkUrl");
    let primary_link_label_raw = property("primaryLinkLabel");
    let secondary_links_raw = property("secondaryLinks");

    // isNonEmptyString(secondaryLinksRaw) ? parseJson(secondaryLinksRaw) : secondaryLinksRaw
    let parsed_secondary: Option<Value> = match secondary_links_raw {
        Some(Value::String(text)) if !text.is_empty() => parse_json(JsValue::String(text)),
        other => other.cloned(),
    };

    let removed = remove_empty_links(
        parser,
        primary_link_url_raw,
        primary_link_label_raw,
        parsed_secondary.as_ref(),
    )?;

    let processed: Vec<JsTree> = removed
        .secondary_links
        .iter()
        .map(|link| {
            let mut entries = vec![(
                "url".to_string(),
                JsTree::String(get_link_url_normalizer(parser, settings_type, &link.url)),
            )];
            if let Some(label) = &link.label {
                entries.push(("label".to_string(), JsTree::from(label)));
            }
            JsTree::Object(entries)
        })
        .collect();

    let mut entries = spread_entries(input);
    set_entry(
        &mut entries,
        "primaryLinkUrl",
        match &removed.primary_link_url {
            Some(url) => JsTree::String(get_link_url_normalizer(parser, settings_type, url)),
            None => JsTree::Null,
        },
    );
    set_entry(
        &mut entries,
        "primaryLinkLabel",
        JsTree::from(&removed.primary_link_label),
    );
    set_entry(
        &mut entries,
        "secondaryLinks",
        if processed.is_empty() {
            JsTree::Null
        } else {
            JsTree::String(json_stringify(&JsTree::Array(processed)).unwrap_or_default())
        },
    );
    Ok(JsTree::Object(entries))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::url_helpers::DefaultUrlParser;
    use serde_json::{json, Map};

    /// `toEqual`: object key order irrelevant.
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

    fn assert_to_equal(result: &JsTree, expected: Value) {
        assert_eq!(sorted(result), sorted(&JsTree::from(&expected)));
    }

    fn removed_to_tree(removed: &RemovedLinks) -> JsTree {
        JsTree::Object(vec![
            (
                "primaryLinkUrl".into(),
                removed
                    .primary_link_url
                    .clone()
                    .map_or(JsTree::Null, JsTree::String),
            ),
            (
                "primaryLinkLabel".into(),
                JsTree::from(&removed.primary_link_label),
            ),
            (
                "secondaryLinks".into(),
                JsTree::Array(
                    removed
                        .secondary_links
                        .iter()
                        .map(|link| {
                            let mut entries =
                                vec![("url".to_string(), JsTree::String(link.url.clone()))];
                            if let Some(label) = &link.label {
                                entries.push(("label".to_string(), JsTree::from(label)));
                            }
                            JsTree::Object(entries)
                        })
                        .collect(),
                ),
            ),
        ])
    }

    fn remove(
        primary: Value,
        label: Value,
        secondary: Value,
    ) -> Result<RemovedLinks, LinksTransformError> {
        remove_empty_links(
            &DefaultUrlParser,
            Some(&primary),
            Some(&label),
            Some(&secondary),
        )
    }

    // ---- remove-empty-links.spec.ts: 9 cases -----------------------------------------------------

    #[test]
    fn remove_returns_null_values_when_all_inputs_are_empty() {
        let result = remove(Value::Null, Value::Null, json!([])).unwrap();
        assert_to_equal(
            &removed_to_tree(&result),
            json!({"primaryLinkUrl": null, "primaryLinkLabel": null, "secondaryLinks": []}),
        );
        let result = remove(Value::Null, Value::Null, Value::Null).unwrap();
        assert_to_equal(
            &removed_to_tree(&result),
            json!({"primaryLinkUrl": null, "primaryLinkLabel": null, "secondaryLinks": []}),
        );
    }

    #[test]
    fn remove_keeps_valid_primary_link_and_removes_empty_secondary_links() {
        let result = remove(
            json!("https://www.twenty.com"),
            json!("Twenty Website"),
            json!([]),
        )
        .unwrap();
        assert_to_equal(
            &removed_to_tree(&result),
            json!({"primaryLinkUrl": "https://www.twenty.com", "primaryLinkLabel": "Twenty Website", "secondaryLinks": []}),
        );
    }

    #[test]
    fn remove_promotes_first_valid_secondary_link_to_primary() {
        let result = remove(
            Value::Null,
            Value::Null,
            json!([
                {"url": "https://docs.twenty.com", "label": "Documentation"},
                {"url": "https://github.com/twentyhq/twenty", "label": "GitHub"}
            ]),
        )
        .unwrap();
        assert_to_equal(
            &removed_to_tree(&result),
            json!({"primaryLinkUrl": "https://docs.twenty.com", "primaryLinkLabel": "Documentation",
                   "secondaryLinks": [{"url": "https://github.com/twentyhq/twenty", "label": "GitHub"}]}),
        );
    }

    /// `expect.objectContaining({ constructor: RecordTransformerException, code: INVALID_URL, message })`
    fn assert_invalid_url(result: Result<RemovedLinks, LinksTransformError>) {
        match result.expect_err("throws") {
            LinksTransformError::Exception(exception) => {
                assert_eq!(
                    *exception.code(),
                    RecordTransformerExceptionCode::InvalidUrl
                );
                assert_eq!(exception.message(), "The URL of the link is not valid");
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn remove_throws_when_primary_link_url_is_invalid() {
        assert_invalid_url(remove(json!("lydia,com"), json!("Invalid URL"), json!([])));
    }

    #[test]
    fn remove_throws_when_any_secondary_link_url_is_invalid() {
        assert_invalid_url(remove(
            json!("https://www.twenty.com"),
            json!("Twenty Website"),
            json!([{"url": "wikipedia", "label": "Invalid URL"}]),
        ));
    }

    #[test]
    fn remove_throws_when_both_primary_and_secondary_urls_are_invalid() {
        assert_invalid_url(remove(
            json!("lydia,com"),
            json!("Invalid URL"),
            json!([{"url": "wikipedia", "label": "Invalid URL"}]),
        ));
    }

    #[test]
    fn remove_handles_empty_or_null_secondary_links() {
        let result = remove(
            json!("https://www.twenty.com"),
            json!("Twenty Website"),
            json!([{"url": "", "label": "Empty URL"}, {"url": null, "label": "Null URL"}]),
        )
        .unwrap();
        assert_to_equal(
            &removed_to_tree(&result),
            json!({"primaryLinkUrl": "https://www.twenty.com", "primaryLinkLabel": "Twenty Website", "secondaryLinks": []}),
        );
    }

    #[test]
    fn remove_returns_empty_state_when_there_are_no_valid_urls() {
        let result = remove(
            json!(""),
            json!("Empty URL"),
            json!([{"url": null, "label": "Null URL"}, {"url": "", "label": "Empty URL"}]),
        )
        .unwrap();
        assert_to_equal(
            &removed_to_tree(&result),
            json!({"primaryLinkUrl": null, "primaryLinkLabel": null, "secondaryLinks": []}),
        );
    }

    #[test]
    fn remove_keeps_valid_urls_with_null_labels() {
        let result = remove(
            json!("https://www.twenty.com"),
            Value::Null,
            json!([{"url": "https://docs.twenty.com", "label": null}]),
        )
        .unwrap();
        assert_to_equal(
            &removed_to_tree(&result),
            json!({"primaryLinkUrl": "https://www.twenty.com", "primaryLinkLabel": null,
                   "secondaryLinks": [{"url": "https://docs.twenty.com", "label": null}]}),
        );
    }

    // ---- transform-emails-value.util.spec.ts: 15 cases -------------------------------------------

    fn emails(value: Value) -> JsTree {
        transform_emails_value(Some(&value))
    }

    fn entry<'a>(tree: &'a JsTree, key: &str) -> Option<&'a JsTree> {
        match tree {
            JsTree::Object(entries) => entries.iter().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }

    #[test]
    fn emails_returns_undefined_when_value_is_undefined() {
        assert_eq!(transform_emails_value(None), JsTree::Undefined);
    }
    #[test]
    fn emails_returns_null_when_value_is_null() {
        assert_eq!(emails(Value::Null), JsTree::Null);
    }
    #[test]
    fn emails_converts_primary_email_to_lowercase() {
        let result = emails(json!({"primaryEmail": "TEST@EXAMPLE.COM", "additionalEmails": null}));
        assert_eq!(
            entry(&result, "primaryEmail"),
            Some(&JsTree::String("test@example.com".into()))
        );
    }
    #[test]
    fn emails_primary_email_null_when_empty_string() {
        let result = emails(json!({"primaryEmail": "", "additionalEmails": null}));
        assert_eq!(entry(&result, "primaryEmail"), Some(&JsTree::Null));
    }
    #[test]
    fn emails_primary_email_null_when_null() {
        let result = emails(json!({"primaryEmail": null, "additionalEmails": null}));
        assert_eq!(entry(&result, "primaryEmail"), Some(&JsTree::Null));
    }
    #[test]
    fn emails_primary_email_null_when_undefined() {
        let result = emails(json!({"additionalEmails": null}));
        assert_eq!(entry(&result, "primaryEmail"), Some(&JsTree::Null));
    }
    #[test]
    fn emails_converts_additional_emails_array_to_lowercase_json_string() {
        let result = emails(
            json!({"primaryEmail": "test@example.com", "additionalEmails": ["USER1@EXAMPLE.COM", "USER2@EXAMPLE.COM"]}),
        );
        assert_eq!(
            entry(&result, "additionalEmails"),
            Some(&JsTree::String(
                "[\"user1@example.com\",\"user2@example.com\"]".into()
            ))
        );
    }
    #[test]
    fn emails_parses_and_lowercases_additional_emails_json_string() {
        let result = emails(
            json!({"primaryEmail": "test@example.com", "additionalEmails": "[\"USER1@EXAMPLE.COM\",\"USER2@EXAMPLE.COM\"]"}),
        );
        assert_eq!(
            entry(&result, "additionalEmails"),
            Some(&JsTree::String(
                "[\"user1@example.com\",\"user2@example.com\"]".into()
            ))
        );
    }
    #[test]
    fn emails_additional_emails_null_when_empty_array() {
        let result = emails(json!({"primaryEmail": "test@example.com", "additionalEmails": []}));
        assert_eq!(entry(&result, "additionalEmails"), Some(&JsTree::Null));
    }
    #[test]
    fn emails_additional_emails_null_when_null() {
        let result = emails(json!({"primaryEmail": "test@example.com", "additionalEmails": null}));
        assert_eq!(entry(&result, "additionalEmails"), Some(&JsTree::Null));
    }
    #[test]
    fn emails_handles_mixed_case_additional_emails() {
        let result = emails(
            json!({"primaryEmail": "test@example.com", "additionalEmails": ["Test1@Example.COM", "TEST2@example.com"]}),
        );
        assert_eq!(
            entry(&result, "additionalEmails"),
            Some(&JsTree::String(
                "[\"test1@example.com\",\"test2@example.com\"]".into()
            ))
        );
    }
    #[test]
    fn emails_transforms_both_primary_and_additional() {
        let result = emails(
            json!({"primaryEmail": "PRIMARY@EXAMPLE.COM", "additionalEmails": ["ADDITIONAL1@EXAMPLE.COM", "ADDITIONAL2@EXAMPLE.COM"]}),
        );
        assert_to_equal(
            &result,
            json!({"primaryEmail": "primary@example.com",
                   "additionalEmails": "[\"additional1@example.com\",\"additional2@example.com\"]"}),
        );
    }
    #[test]
    fn emails_primary_null_and_additional_exist() {
        let result =
            emails(json!({"primaryEmail": null, "additionalEmails": ["USER@EXAMPLE.COM"]}));
        assert_to_equal(
            &result,
            json!({"primaryEmail": null, "additionalEmails": "[\"user@example.com\"]"}),
        );
    }
    #[test]
    fn emails_primary_exists_and_additional_null() {
        let result = emails(json!({"primaryEmail": "USER@EXAMPLE.COM", "additionalEmails": null}));
        assert_to_equal(
            &result,
            json!({"primaryEmail": "user@example.com", "additionalEmails": null}),
        );
    }
    #[test]
    fn emails_handles_empty_value_object() {
        let result = emails(json!({}));
        // `{ primaryEmail: null, additionalEmails: undefined }`: toEqual ignores the undefined key
        assert_to_equal(&result, json!({"primaryEmail": null}));
        assert_eq!(entry(&result, "additionalEmails"), None);
    }

    // ---- transform-links-value.util.spec.ts: 9 cases ---------------------------------------------

    fn links(input: Value, settings_type: Option<&str>) -> JsTree {
        transform_links_value(&DefaultUrlParser, Some(&input), settings_type).unwrap()
    }

    #[test]
    fn links_handles_null_undefined_and_empty_object_values() {
        assert_eq!(
            transform_links_value(&DefaultUrlParser, Some(&Value::Null), None).unwrap(),
            JsTree::Null
        );
        assert_eq!(
            transform_links_value(&DefaultUrlParser, None, None).unwrap(),
            JsTree::Undefined
        );
        assert_to_equal(
            &links(json!({}), None),
            json!({"primaryLinkLabel": null, "primaryLinkUrl": null, "secondaryLinks": null}),
        );
    }

    fn primary(url: &str, expected: &str) {
        assert_to_equal(
            &links(
                json!({"primaryLinkUrl": url, "primaryLinkLabel": "Example", "secondaryLinks": null}),
                None,
            ),
            json!({"primaryLinkUrl": expected, "primaryLinkLabel": "Example", "secondaryLinks": null}),
        );
    }

    #[test]
    fn links_primary_transforms_uppercase() {
        primary("HTTPS://EXAMPLE.COM", "https://example.com");
    }
    #[test]
    fn links_primary_removes_trailing_slash() {
        primary("https://example.com/", "https://example.com");
    }
    #[test]
    fn links_primary_works_without_protocol() {
        primary("example.com", "example.com");
    }
    #[test]
    fn links_primary_works_with_www() {
        primary("www.example.com", "www.example.com");
    }
    #[test]
    fn links_primary_preserves_percent_encoded_payloads() {
        let url = "https://www.google.com/maps/place/Birdie+-+Eventlocation/data=!4m7!3m6!1s0x479e7674e1702985:0xe482992505cb1ba4!8m2!3d48.1584971!4d11.5538261!16s%2Fg%2F1ptwh8096!19sChIJhSlw4XR2nkcRpBvLBSWZguQ?authuser=0&hl=en&rclk=1";
        let secondary = "[{\"url\":\"https://example.com/test%2520name\",\"label\":\"Encoded secondary link\"}]";
        assert_to_equal(
            &links(
                json!({"primaryLinkUrl": url, "primaryLinkLabel": "Birdie", "secondaryLinks": secondary}),
                None,
            ),
            json!({"primaryLinkUrl": url, "primaryLinkLabel": "Birdie", "secondaryLinks": secondary}),
        );
    }
    #[test]
    fn links_url_typed_field_keeps_the_whole_url() {
        let input = json!({"primaryLinkUrl": "HTTPS://WWW.EXAMPLE.COM/careers?utm=1", "primaryLinkLabel": "Example", "secondaryLinks": null});
        let typed = links(input.clone(), Some("url"));
        assert_eq!(typed, links(input, None));
        assert_eq!(
            entry(&typed, "primaryLinkUrl"),
            Some(&JsTree::String(
                "https://www.example.com/careers?utm=1".into()
            ))
        );
    }
    #[test]
    fn links_domain_typed_reduces_every_spelling_to_the_same_value() {
        let normalized: Vec<JsTree> = [
            "example.com",
            "www.example.com",
            "HTTPS://WWW.EXAMPLE.COM/",
            "http://example.com/careers?utm=1",
        ]
        .iter()
        .map(|url| {
            let result = links(
                json!({"primaryLinkUrl": url, "primaryLinkLabel": "Example"}),
                Some("domain"),
            );
            entry(&result, "primaryLinkUrl")
                .cloned()
                .expect("primaryLinkUrl")
        })
        .collect();
        assert_eq!(normalized, vec![JsTree::String("example.com".into()); 4]);
    }
    #[test]
    fn links_domain_typed_reduces_secondary_links_to_bare_domains() {
        let input = json!({
            "primaryLinkUrl": "https://example.com",
            "primaryLinkLabel": "Example",
            "secondaryLinks": "[{\"url\":\"https://www.example-old.com/about\",\"label\":\"Old domain\"}]"
        });
        assert_to_equal(
            &links(input, Some("domain")),
            json!({"primaryLinkUrl": "example.com", "primaryLinkLabel": "Example",
                   "secondaryLinks": "[{\"url\":\"example-old.com\",\"label\":\"Old domain\"}]"}),
        );
    }

    // ---- own tests -------------------------------------------------------------------------------

    #[test]
    fn json_stringify_matches_js_for_numbers_strings_and_key_order() {
        let tree = JsTree::from(
            &json!({"b": 1.5, "a": [1e21, 0.1, -0.0, "x\"y\n\u{7f}\u{2028}"], "2": null, "1": true}),
        );
        assert_eq!(
            json_stringify(&tree).as_deref(),
            Some(
                "{\"1\":true,\"2\":null,\"b\":1.5,\"a\":[1e+21,0.1,0,\"x\\\"y\\n\u{7f}\u{2028}\"]}"
            )
        );
        assert_eq!(json_stringify(&JsTree::Undefined), None);
        assert_eq!(
            json_stringify(&JsTree::Array(vec![
                JsTree::Undefined,
                JsTree::Number(f64::NAN)
            ]))
            .as_deref(),
            Some("[null,null]")
        );
    }

    #[test]
    fn parse_json_quirks() {
        assert_eq!(parse_json(JsValue::String("1,2")), Some(json!(1)));
        assert_eq!(parse_json(JsValue::String(" ")), None);
        assert_eq!(parse_json(JsValue::String("[1,2]")), Some(json!([1, 2])));
        assert_eq!(parse_json(JsValue::String("nope")), Some(Value::Null));
        assert_eq!(parse_json(JsValue::String("")), Some(Value::Null));
        assert_eq!(parse_json(JsValue::Number(5.0)), Some(json!(5)));
    }

    #[test]
    fn a_non_iterable_secondary_links_value_is_a_type_error_and_a_string_is_spread() {
        let error = remove_empty_links(&DefaultUrlParser, None, None, Some(&json!(5))).unwrap_err();
        assert_eq!(error.message(), "(secondaryLinks ?? []) is not iterable");
        assert!(remove_empty_links(&DefaultUrlParser, None, None, Some(&json!("ab"))).is_ok());
        // a string input spreads into index keys
        let result = links(json!("ab"), None);
        assert_eq!(entry(&result, "0"), Some(&JsTree::String("a".into())));
    }

    #[test]
    fn short_inputs_never_panic() {
        for value in [
            json!(null),
            json!(""),
            json!("["),
            json!([]),
            json!({}),
            json!([null]),
            json!(5),
        ] {
            let _ = transform_emails_value(Some(&value));
            let _ = transform_links_value(&DefaultUrlParser, Some(&value), Some("domain"));
            let _ = remove_empty_links(&DefaultUrlParser, Some(&value), Some(&value), Some(&value));
            let _ = parse_json(JsValue::from(&value));
        }
        let _ = Map::new();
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
    fn golden_transform_emails_links() {
        use crate::golden::{self, clean, js_value_of, tag, Outcome};

        let golden = golden::load(include_str!(
            "../../../contract/js-golden/transform-emails-links.json"
        ));
        let stats = golden::replay("transform-emails-links", &golden, |row| {
            let function = row.function.as_deref().unwrap_or_default();
            // an object property that is the undefined tag is an absent one
            let property = |source: &Value, key: &str| -> Result<Option<Value>, String> {
                match source.get(key) {
                    None => Ok(None),
                    Some(value) => clean(value),
                }
            };
            let throws = |error: LinksTransformError| match error {
                LinksTransformError::Exception(exception) => Outcome::Throws {
                    message: exception.message().to_string(),
                    code: Some(exception.code().as_str().to_string()),
                    user_friendly_message: Some(exception.user_friendly_message().to_string()),
                },
                LinksTransformError::TypeError(message) => Outcome::Throws {
                    message,
                    code: None,
                    user_friendly_message: None,
                },
            };
            match function {
                "parseJson" => {
                    let raw = row
                        .input
                        .get("rawJson")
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
                    Outcome::Output(match parse_json(value) {
                        Some(value) => value,
                        None => golden::undefined(),
                    })
                }
                "transformEmailsValue" => {
                    // NaN / Infinity / -0 at the top level only matter as "a defined value that is no
                    // object", given back as it is: any number does
                    if row
                        .input
                        .get("value")
                        .and_then(tag)
                        .is_some_and(|t| t != "undefined")
                    {
                        let given_back = tagged(&transform_emails_value(Some(&json!(0))))
                            == tagged(&JsTree::from(&json!(0)));
                        return if given_back {
                            Outcome::Output(row.input["value"].clone())
                        } else {
                            Outcome::Unsupported("a number is not given back".into())
                        };
                    }
                    let value = match property(&row.input, "value") {
                        Ok(value) => value,
                        Err(why) => return Outcome::Unsupported(why),
                    };
                    Outcome::Output(tagged(&transform_emails_value(value.as_ref())))
                }
                "removeEmptyLinks" => {
                    let (url, label, secondary) = match (
                        property(&row.input, "primaryLinkUrl"),
                        property(&row.input, "primaryLinkLabel"),
                        property(&row.input, "secondaryLinks"),
                    ) {
                        (Ok(a), Ok(b), Ok(c)) => (a, b, c),
                        _ => return Outcome::Unsupported("tagged value".into()),
                    };
                    match remove_empty_links(
                        &DefaultUrlParser,
                        url.as_ref(),
                        label.as_ref(),
                        secondary.as_ref(),
                    ) {
                        Ok(removed) => Outcome::Output(tagged(&removed_to_tree(&removed))),
                        Err(error) => throws(error),
                    }
                }
                "transformLinksValue" => {
                    let input = match property(&row.input, "input") {
                        Ok(value) => value,
                        Err(why) => return Outcome::Unsupported(why),
                    };
                    let settings_type = row
                        .input
                        .get("settings")
                        .and_then(|s| s.get("type"))
                        .and_then(|t| t.as_str());
                    match transform_links_value(&DefaultUrlParser, input.as_ref(), settings_type) {
                        Ok(tree) => Outcome::Output(tagged(&tree)),
                        Err(error) => throws(error),
                    }
                }
                other => Outcome::Unsupported(format!("function {other:?}")),
            }
        });
        // 1697 rows: 1695 required, 1 function value (not expressible) and 1 optional row
        // (parseJson('1e999'): JSON.parse gives Infinity, serde_json rejects the number: the
        // declared JSON.parse difference, counted here and listed in the log)
        assert_eq!(stats.replayed, 1695);
        assert_eq!(stats.not_expressible, 1);
        assert_eq!(stats.optional_replayed, 1);
        assert_eq!(stats.optional_mismatched, 1);
    }
}
