//! Q-030 `merge_field_values`: the rules for merging several records into one (`mergeMany`).
//!
//! Ports, all under `packages/twenty-server/src/engine/api/graphql/graphql-query-runner/utils/`:
//! `has-record-field-value.util.ts` -> [`has_record_field_value`], `default-merge-field-value.util.ts` ->
//! [`default_merge_field_value`], `merge-array-field-values.util.ts` -> [`merge_array_field_values`],
//! `merge-emails-field-values.util.ts` -> [`merge_emails_field_values`], `merge-links-field-values.util.ts` ->
//! [`merge_links_field_values`], `merge-phones-field-values.util.ts` -> [`merge_phones_field_values`],
//! `merge-relation-field-values-for-dry-run-record.util.ts` -> [`merge_relation_field_values_for_dry_run_record`],
//! `merge-field-values.util.ts` -> [`merge_field_values`]; `parseArrayOrJsonStringToArray`
//! (`parse-additional-items.util.ts`) is [`parse_array_or_json_string_to_array`] over [`MergeValue`].
//!
//! # Values
//!
//! The merge functions see whatever the stored records hold, so the value type is [`MergeValue`]: JSON plus
//! `undefined`, `NaN` / `-0` / infinities (a plain `f64`), a `Date` (carried as its ISO text, `None` = an
//! Invalid Date) and a function value. Objects keep the order of their own keys.
//!
//! # JS semantics reproduced (each pinned by the golden rows of `merge-field-values.json`)
//!
//! - Reading a property of `null` / `undefined` throws V8's TypeError (`Cannot read properties of null (reading
//!   'url')`), reading one of a string, number, boolean, array or Date gives `undefined` ([`MergeValue::property`]);
//!   the reads happen in upstream's order, so the first failing read decides the message.
//! - `new Set(values)` and `uniqBy(list, 'url')` compare with SameValueZero: `1` and `1.0` and `0` and `-0` are one
//!   value, `1` and `'1'` are two, an object, array or Date is a distinct reference every time (two equal-looking
//!   ones never collapse). `new Set` also turns `-0` into `+0`. `Map.set(id, relation)` overwrites in place and
//!   keeps the first position.
//! - `||` uses JS truthiness (`0`, `-0`, `NaN`, `''`, `false` are falsy), `!==` is strict equality.
//! - `Array.from(new Set(all)).filter(email => email !== primaryEmail)`: the primary value is a primitive in every
//!   golden row.
//!
//! Not covered (listed in the log): a primary value (`primaryEmail`, `primaryLinkUrl`, `primaryPhoneNumber`) that
//! is an object, array or Date - upstream compares it by reference with the copy it pushed into the list, which
//! cannot be said in a value type that has no identity (a validated record never holds one); the same reference
//! occurring twice in one list; `JSON.parse` of a
//! string `additionalEmails` / `secondaryLinks` goes through [`crate::rich_text_support::js_json_parse`] (its
//! declared differences: lone surrogate escapes, numbers beyond the double range, nesting deeper than 1000).

use crate::filter_arg_processor::OBJECT_PROTOTYPE_KEYS;
use crate::js::{js_number_to_string, js_trim};
use crate::port_metadata::RelationType;
use crate::record_update_merge::build_object;
use crate::rich_text_support::js_json_parse;
use crm_core::metadata::FieldType;
use serde_json::{json, Map, Value};

/// A JS value as the merge functions see it.
#[derive(Debug, Clone, PartialEq)]
pub enum MergeValue {
    Undefined,
    Null,
    Bool(bool),
    /// May be NaN, infinite or `-0`.
    Number(f64),
    String(String),
    Array(Vec<MergeValue>),
    /// Own enumerable keys in JS order.
    Object(Vec<(String, MergeValue)>),
    /// A `Date`: its ISO text, `None` for an Invalid Date (`getTime()` is NaN).
    Date(Option<String>),
    /// A function value (`typeof` is `'function'`; a reference, never equal to another value).
    Function,
}

pub(crate) static UNDEFINED: MergeValue = MergeValue::Undefined;

impl From<&Value> for MergeValue {
    fn from(value: &Value) -> Self {
        match value {
            Value::Null => MergeValue::Null,
            Value::Bool(boolean) => MergeValue::Bool(*boolean),
            Value::Number(number) => MergeValue::Number(number.as_f64().unwrap_or(f64::NAN)),
            Value::String(text) => MergeValue::String(text.clone()),
            Value::Array(items) => MergeValue::Array(items.iter().map(MergeValue::from).collect()),
            Value::Object(map) => MergeValue::Object(
                map.iter()
                    .map(|(key, item)| (key.clone(), MergeValue::from(item)))
                    .collect(),
            ),
        }
    }
}

impl MergeValue {
    /// `typeof value`.
    pub fn type_of(&self) -> &'static str {
        match self {
            MergeValue::Undefined => "undefined",
            MergeValue::Bool(_) => "boolean",
            MergeValue::Number(_) => "number",
            MergeValue::String(_) => "string",
            MergeValue::Function => "function",
            MergeValue::Null
            | MergeValue::Array(_)
            | MergeValue::Object(_)
            | MergeValue::Date(_) => "object",
        }
    }

    /// JS truthiness.
    pub fn is_truthy(&self) -> bool {
        match self {
            MergeValue::Undefined | MergeValue::Null => false,
            MergeValue::Bool(boolean) => *boolean,
            MergeValue::Number(number) => !(number.is_nan() || *number == 0.0),
            MergeValue::String(text) => !text.is_empty(),
            MergeValue::Array(_)
            | MergeValue::Object(_)
            | MergeValue::Date(_)
            | MergeValue::Function => true,
        }
    }

    /// `value.key`: V8's TypeError for `null` / `undefined`, `undefined` for a missing key or a value whose
    /// prototype has no such member (the keys used here are never `length` or an index).
    pub fn property(&self, key: &str) -> Result<&MergeValue, MergeError> {
        match self {
            MergeValue::Undefined | MergeValue::Null => Err(MergeError::type_error(format!(
                "Cannot read properties of {} (reading '{key}')",
                if matches!(self, MergeValue::Null) {
                    "null"
                } else {
                    "undefined"
                }
            ))),
            MergeValue::Object(entries) => Ok(entries
                .iter()
                .find(|(name, _)| name == key)
                .map(|(_, value)| value)
                .unwrap_or(&UNDEFINED)),
            _ => Ok(&UNDEFINED),
        }
    }

    /// `value?.key` (never throws).
    pub fn optional_property(&self, key: &str) -> &MergeValue {
        self.property(key).unwrap_or(&UNDEFINED)
    }

    /// `isDefined`: neither `undefined` nor `null`.
    pub fn is_defined(&self) -> bool {
        !matches!(self, MergeValue::Undefined | MergeValue::Null)
    }

    /// The tagged golden form (`eck/contract/js-golden/README.md`); an Invalid Date is `{"$js":"Date","iso":null}`.
    pub fn to_tagged(&self) -> Value {
        match self {
            MergeValue::Undefined => json!({"$js": "undefined"}),
            MergeValue::Null => Value::Null,
            MergeValue::Bool(boolean) => json!(boolean),
            MergeValue::Number(number) => {
                if number.is_nan() {
                    json!({"$js": "NaN"})
                } else if *number == f64::INFINITY {
                    json!({"$js": "Infinity"})
                } else if *number == f64::NEG_INFINITY {
                    json!({"$js": "-Infinity"})
                } else if *number == 0.0 && number.is_sign_negative() {
                    json!({"$js": "-0"})
                } else {
                    serde_json::Number::from_f64(*number).map_or(Value::Null, Value::Number)
                }
            }
            MergeValue::String(text) => json!(text),
            MergeValue::Array(items) => {
                Value::Array(items.iter().map(MergeValue::to_tagged).collect())
            }
            MergeValue::Object(entries) => {
                let mut map = Map::new();
                for (key, value) in entries {
                    map.insert(key.clone(), value.to_tagged());
                }
                Value::Object(map)
            }
            MergeValue::Date(iso) => json!({"$js": "Date", "iso": iso}),
            MergeValue::Function => json!({"$js": "function"}),
        }
    }

    /// The inverse of [`MergeValue::to_tagged`] for the tags the golden rows use.
    pub fn from_tagged(value: &Value) -> MergeValue {
        match value {
            Value::Object(map) if map.contains_key("$js") => match map["$js"].as_str() {
                Some("undefined") => MergeValue::Undefined,
                Some("NaN") => MergeValue::Number(f64::NAN),
                Some("Infinity") => MergeValue::Number(f64::INFINITY),
                Some("-Infinity") => MergeValue::Number(f64::NEG_INFINITY),
                Some("-0") => MergeValue::Number(-0.0),
                Some("Date") => MergeValue::Date(map["iso"].as_str().map(String::from)),
                Some("function") => MergeValue::Function,
                other => panic!("tag {other:?} is not expressible here"),
            },
            Value::Array(items) => {
                MergeValue::Array(items.iter().map(MergeValue::from_tagged).collect())
            }
            Value::Object(map) => MergeValue::Object(
                map.iter()
                    .map(|(key, item)| (key.clone(), MergeValue::from_tagged(item)))
                    .collect(),
            ),
            other => MergeValue::from(other),
        }
    }
}

/// A thrown JS error: its class (`Error` or `TypeError`) and message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MergeError {
    pub class: &'static str,
    pub message: String,
}

impl MergeError {
    fn error(message: String) -> Self {
        MergeError {
            class: "Error",
            message,
        }
    }

    fn type_error(message: String) -> Self {
        MergeError {
            class: "TypeError",
            message,
        }
    }
}

/// `{ value, recordId }`.
#[derive(Debug, Clone, PartialEq)]
pub struct RecordWithValue {
    pub value: MergeValue,
    pub record_id: String,
}

/// SameValueZero for a value of the list (an object, array or Date is a reference: equal to no other value).
pub(crate) fn same_value_zero(a: &MergeValue, b: &MergeValue) -> bool {
    match (a, b) {
        (MergeValue::Undefined, MergeValue::Undefined) | (MergeValue::Null, MergeValue::Null) => {
            true
        }
        (MergeValue::Bool(x), MergeValue::Bool(y)) => x == y,
        (MergeValue::Number(x), MergeValue::Number(y)) => (x.is_nan() && y.is_nan()) || x == y,
        (MergeValue::String(x), MergeValue::String(y)) => x == y,
        _ => false,
    }
}

/// Strict equality `===` for the primitives that can be compared here (objects are references: never equal).
pub(crate) fn strict_equals(a: &MergeValue, b: &MergeValue) -> bool {
    match (a, b) {
        (MergeValue::Number(x), MergeValue::Number(y)) => x == y,
        _ => same_value_zero(a, b),
    }
}

/// `Array.from(new Set(values))`: first occurrence kept, `-0` stored as `+0`.
pub(crate) fn unique_set(values: Vec<MergeValue>) -> Vec<MergeValue> {
    let mut out: Vec<MergeValue> = Vec::new();
    for value in values {
        if !out.iter().any(|kept| same_value_zero(kept, &value)) {
            out.push(match value {
                MergeValue::Number(0.0) => MergeValue::Number(0.0),
                other => other,
            });
        }
    }
    out
}

/// `uniqBy(list, key)` of `lodash.uniqby`: the first item of each SameValueZero key (`-0` is `0`), keys read with
/// lodash's `property` (a missing object or key reads `undefined`, no throw).
fn uniq_by(list: Vec<MergeValue>, key: &str) -> Vec<MergeValue> {
    let mut seen: Vec<MergeValue> = Vec::new();
    let mut out: Vec<MergeValue> = Vec::new();
    for item in list {
        let computed = item.optional_property(key).clone();
        if !seen.iter().any(|kept| same_value_zero(kept, &computed)) {
            seen.push(computed);
            out.push(item);
        }
    }
    out
}

/// `hasRecordFieldValue` (`has-record-field-value.util.ts`): null / undefined no; a string needs a non-blank
/// `trim()`; a number must not be NaN; a boolean always counts; an array needs a length; a Date must be valid; an
/// object needs any value that counts (recursively).
pub fn has_record_field_value(value: &MergeValue) -> bool {
    match value {
        MergeValue::Null | MergeValue::Undefined => false,
        MergeValue::String(text) => !js_trim(text).is_empty(),
        MergeValue::Number(number) => !number.is_nan(),
        // a function is neither of the cases above: upstream's final `return true`
        MergeValue::Bool(_) | MergeValue::Function => true,
        MergeValue::Array(items) => !items.is_empty(),
        MergeValue::Date(iso) => iso.is_some(),
        MergeValue::Object(entries) => entries.iter().any(|(_, item)| has_record_field_value(item)),
    }
}

/// `defaultMergeFieldValue`: the priority record's value when it counts, else the first record's value that
/// counts, else the priority record's own (`null` for none).
pub fn default_merge_field_value(
    records_with_values: &[RecordWithValue],
    priority_record_id: &str,
) -> MergeValue {
    default_merge_field_value_by(records_with_values, priority_record_id, |value| {
        Ok(has_record_field_value(value))
    })
    .unwrap_or(MergeValue::Null)
}

/// `defaultMergeFieldValue` with its `hasValue`.
fn default_merge_field_value_by(
    records_with_values: &[RecordWithValue],
    priority_record_id: &str,
    has_value: impl Fn(&MergeValue) -> Result<bool, MergeError>,
) -> Result<MergeValue, MergeError> {
    let priority_record = records_with_values
        .iter()
        .find(|record| record.record_id == priority_record_id);
    if let Some(record) = priority_record {
        if has_value(&record.value)? {
            return Ok(record.value.clone());
        }
    }
    for record in records_with_values {
        if has_value(&record.value)? {
            return Ok(record.value.clone());
        }
    }
    Ok(priority_record
        .map(|record| record.value.clone())
        .filter(MergeValue::is_defined)
        .unwrap_or(MergeValue::Null))
}

/// `sortPriorityRecordFirst`.
fn priority_record_first<'r>(
    records_with_values: &'r [RecordWithValue],
    priority_record_id: &'r str,
) -> impl Iterator<Item = &'r RecordWithValue> {
    let is_priority = move |record: &&RecordWithValue| record.record_id == priority_record_id;
    records_with_values
        .iter()
        .filter(is_priority)
        .chain(records_with_values.iter().filter(move |r| !is_priority(r)))
}

/// `categoryByEmail` / `categoryByNumber`: a plain object filled with `??=`, read for non-empty texts only.
#[derive(Default)]
struct Categories(Vec<(String, MergeValue)>);

impl Categories {
    fn add(&mut self, key: &str, category: &MergeValue) {
        if OBJECT_PROTOTYPE_KEYS.contains(&key) {
            return;
        }
        match self.0.iter_mut().find(|(name, _)| name == key) {
            Some((_, kept)) if kept.is_defined() => {}
            Some((_, kept)) => *kept = category.clone(),
            None => self.0.push((key.to_string(), category.clone())),
        }
    }

    fn get(&self, key: &MergeValue) -> Option<(String, MergeValue)> {
        let key = match key {
            MergeValue::String(text) => text.clone(),
            MergeValue::Number(number) => js_number_to_string(*number),
            _ => return None,
        };
        self.0
            .iter()
            .find(|(name, _)| *name == key)
            .filter(|(_, category)| is_non_empty_string(category))
            .cloned()
    }
}

fn is_non_empty_string(value: &MergeValue) -> bool {
    matches!(value, MergeValue::String(text) if !text.is_empty())
}

/// `mergeArrayFieldValues`: the union of the arrays (items that count, distinct), `null` when empty; a value that
/// is not an array (and not null / undefined) throws `Expected array value but received <typeof>`.
pub fn merge_array_field_values(
    records_with_values: &[RecordWithValue],
) -> Result<MergeValue, MergeError> {
    let mut all_values: Vec<MergeValue> = Vec::new();
    for record in records_with_values {
        match &record.value {
            MergeValue::Null | MergeValue::Undefined => {}
            MergeValue::Array(items) => all_values.extend(
                items
                    .iter()
                    .filter(|item| has_record_field_value(item))
                    .cloned(),
            ),
            other => {
                return Err(MergeError::error(format!(
                    "Expected array value but received {}",
                    other.type_of()
                )))
            }
        }
    }
    let unique = unique_set(all_values);
    Ok(if unique.is_empty() {
        MergeValue::Null
    } else {
        MergeValue::Array(unique)
    })
}

/// `parseArrayOrJsonStringToArray` (`parse-additional-items.util.ts`): an array as it is, a string through
/// `JSON.parse` when that gives an array, else `[]`.
pub fn parse_array_or_json_string_to_array(value: &MergeValue) -> Vec<MergeValue> {
    match value {
        MergeValue::Array(items) => items.clone(),
        MergeValue::String(text) => match js_json_parse(text) {
            Some(Value::Array(items)) => items.iter().map(MergeValue::from).collect(),
            _ => Vec::new(),
        },
        _ => Vec::new(),
    }
}

fn string(text: &str) -> MergeValue {
    MergeValue::String(text.to_string())
}

fn object(entries: Vec<(&str, MergeValue)>) -> MergeValue {
    MergeValue::Object(
        entries
            .into_iter()
            .map(|(key, value)| (key.to_string(), value))
            .collect(),
    )
}

fn list_or_null(list: Vec<MergeValue>) -> MergeValue {
    if list.is_empty() {
        MergeValue::Null
    } else {
        MergeValue::Array(list)
    }
}

/// `mergeEmailsFieldValues`: the priority record's primary e-mail when it counts, else the first that counts
/// (`|| ''`); every primary and additional e-mail that counts, distinct, without the chosen primary.
pub fn merge_emails_field_values(
    records_with_values: &[RecordWithValue],
    priority_record_id: &str,
) -> Result<MergeValue, MergeError> {
    if records_with_values.is_empty() {
        return Ok(object(vec![
            ("primaryEmail", string("")),
            ("additionalEmails", MergeValue::Null),
        ]));
    }

    let priority_record = records_with_values
        .iter()
        .find(|record| record.record_id == priority_record_id);
    let mut priority_has_value = None;
    if let Some(record) = priority_record {
        let primary = record.value.property("primaryEmail")?;
        if has_record_field_value(primary) {
            priority_has_value = Some(primary.clone());
        }
    }
    let primary_email = match priority_has_value {
        Some(primary) => primary,
        None => {
            let mut fallback = None;
            for record in records_with_values {
                if has_record_field_value(record.value.property("primaryEmail")?) {
                    fallback = Some(record);
                    break;
                }
            }
            match fallback {
                Some(record) => {
                    let primary = record.value.property("primaryEmail")?;
                    if primary.is_truthy() {
                        primary.clone()
                    } else {
                        string("")
                    }
                }
                None => string(""),
            }
        }
    };

    let mut category_by_email = Categories::default();
    for record in priority_record_first(records_with_values, priority_record_id) {
        let parsed;
        let categories = match record.value.property("categories")? {
            MergeValue::String(text) => {
                parsed =
                    js_json_parse(text).map_or(MergeValue::Null, |json| MergeValue::from(&json));
                &parsed
            }
            other => other,
        };
        match categories {
            MergeValue::Object(entries) => {
                for (email, category) in entries {
                    category_by_email.add(email, category);
                }
            }
            MergeValue::Array(items) => {
                for (index, category) in items.iter().enumerate() {
                    category_by_email.add(&index.to_string(), category);
                }
            }
            _ => {}
        }
    }

    let mut all_emails: Vec<MergeValue> = Vec::new();
    for record in records_with_values {
        let primary = record.value.property("primaryEmail")?;
        if has_record_field_value(primary) {
            all_emails.push(primary.clone());
        }
        let additional =
            parse_array_or_json_string_to_array(record.value.property("additionalEmails")?);
        all_emails.extend(additional.into_iter().filter(has_record_field_value));
    }

    let unique_emails: Vec<MergeValue> = unique_set(all_emails)
        .into_iter()
        .filter(|email| !strict_equals(email, &primary_email))
        .collect();
    let categories: Vec<(String, MergeValue)> = std::iter::once(&primary_email)
        .chain(&unique_emails)
        .filter_map(|email| category_by_email.get(email))
        .collect();
    let mut merged = vec![
        ("primaryEmail", primary_email),
        ("additionalEmails", list_or_null(unique_emails)),
    ];
    if !categories.is_empty() {
        merged.push(("categories", build_object(categories)));
    }
    Ok(object(merged))
}

/// `mergeLinksFieldValues`: primary url and label from the priority record when its url counts, else from the
/// first record whose url counts; every primary and secondary link that counts, distinct by url (first wins),
/// without the chosen primary url.
pub fn merge_links_field_values(
    records_with_values: &[RecordWithValue],
    priority_record_id: &str,
) -> Result<MergeValue, MergeError> {
    if records_with_values.is_empty() {
        return Ok(object(vec![
            ("primaryLinkUrl", string("")),
            ("primaryLinkLabel", string("")),
            ("secondaryLinks", MergeValue::Null),
        ]));
    }

    let mut primary_link_url = string("");
    let mut primary_link_label = string("");

    let priority_record = records_with_values
        .iter()
        .find(|record| record.record_id == priority_record_id);
    let mut taken = false;
    if let Some(record) = priority_record {
        if has_record_field_value(record.value.property("primaryLinkUrl")?) {
            primary_link_url = record.value.property("primaryLinkUrl")?.clone();
            primary_link_label = record.value.property("primaryLinkLabel")?.clone();
            taken = true;
        }
    }
    if !taken {
        let mut fallback = None;
        for record in records_with_values {
            if has_record_field_value(record.value.property("primaryLinkUrl")?) {
                fallback = Some(record);
                break;
            }
        }
        if let Some(record) = fallback {
            primary_link_url = record.value.property("primaryLinkUrl")?.clone();
            primary_link_label = record.value.property("primaryLinkLabel")?.clone();
        }
    }

    let mut all_links: Vec<MergeValue> = Vec::new();
    for record in records_with_values {
        if has_record_field_value(record.value.property("primaryLinkUrl")?) {
            all_links.push(object(vec![
                ("url", record.value.property("primaryLinkUrl")?.clone()),
                ("label", record.value.property("primaryLinkLabel")?.clone()),
            ]));
        }
        let secondary_links =
            parse_array_or_json_string_to_array(record.value.property("secondaryLinks")?);
        for link in secondary_links {
            if has_record_field_value(link.property("url")?) {
                all_links.push(link);
            }
        }
    }

    let unique_links: Vec<MergeValue> = uniq_by(all_links, "url")
        .into_iter()
        .filter(|link| !strict_equals(link.optional_property("url"), &primary_link_url))
        .collect();

    Ok(object(vec![
        ("primaryLinkLabel", primary_link_label),
        ("primaryLinkUrl", primary_link_url),
        ("secondaryLinks", list_or_null(unique_links)),
    ]))
}

/// `mergePhonesFieldValues`: like the links, keyed by `number`; only a real array of `additionalPhones` is read
/// (a JSON string is ignored); with no records the country code is `'US'`.
pub fn merge_phones_field_values(
    records_with_values: &[RecordWithValue],
    priority_record_id: &str,
) -> Result<MergeValue, MergeError> {
    if records_with_values.is_empty() {
        return Ok(object(vec![
            ("primaryPhoneNumber", string("")),
            ("primaryPhoneCountryCode", string("US")),
            ("primaryPhoneCallingCode", string("")),
            ("additionalPhones", MergeValue::Null),
        ]));
    }

    let mut primary_phone_number = string("");
    let mut primary_phone_country_code = MergeValue::Null;
    let mut primary_phone_calling_code = string("");
    let mut primary_phone_category = MergeValue::Null;
    let category_of = |record: &RecordWithValue| -> Result<MergeValue, MergeError> {
        let category = record.value.property("primaryPhoneCategory")?;
        Ok(if category.is_defined() {
            category.clone()
        } else {
            MergeValue::Null
        })
    };

    let priority_record = records_with_values
        .iter()
        .find(|record| record.record_id == priority_record_id);
    let mut taken = false;
    if let Some(record) = priority_record {
        if has_record_field_value(record.value.property("primaryPhoneNumber")?) {
            primary_phone_number = record.value.property("primaryPhoneNumber")?.clone();
            primary_phone_country_code = record.value.property("primaryPhoneCountryCode")?.clone();
            primary_phone_calling_code = record.value.property("primaryPhoneCallingCode")?.clone();
            primary_phone_category = category_of(record)?;
            taken = true;
        }
    }
    if !taken {
        let mut fallback = None;
        for record in records_with_values {
            if has_record_field_value(record.value.property("primaryPhoneNumber")?) {
                fallback = Some(record);
                break;
            }
        }
        if let Some(record) = fallback {
            primary_phone_number = record.value.property("primaryPhoneNumber")?.clone();
            primary_phone_country_code = record.value.property("primaryPhoneCountryCode")?.clone();
            primary_phone_calling_code = record.value.property("primaryPhoneCallingCode")?.clone();
            primary_phone_category = category_of(record)?;
        }
    }

    let mut all_phones: Vec<MergeValue> = Vec::new();
    for record in records_with_values {
        if has_record_field_value(record.value.property("primaryPhoneNumber")?) {
            all_phones.push(object(vec![
                (
                    "number",
                    record.value.property("primaryPhoneNumber")?.clone(),
                ),
                (
                    "countryCode",
                    record.value.property("primaryPhoneCountryCode")?.clone(),
                ),
                (
                    "callingCode",
                    record.value.property("primaryPhoneCallingCode")?.clone(),
                ),
            ]));
        }
        if let MergeValue::Array(phones) = record.value.property("additionalPhones")? {
            for phone in phones {
                if has_record_field_value(phone.property("number")?) {
                    all_phones.push(phone.clone());
                }
            }
        }
    }

    let mut category_by_number = Categories::default();
    for record in priority_record_first(records_with_values, priority_record_id) {
        let mut add = |number: &MergeValue, category: &MergeValue| {
            if let (MergeValue::String(text), true) = (number, is_non_empty_string(category)) {
                if !text.is_empty() {
                    category_by_number.add(text, category);
                }
            }
        };
        add(
            record.value.property("primaryPhoneNumber")?,
            record.value.property("primaryPhoneCategory")?,
        );
        if let MergeValue::Array(phones) = record.value.property("additionalPhones")? {
            for phone in phones {
                add(phone.property("number")?, phone.property("category")?);
            }
        }
    }

    let unique_phones: Vec<MergeValue> = uniq_by(all_phones, "number")
        .into_iter()
        .filter(|phone| !strict_equals(phone.optional_property("number"), &primary_phone_number))
        .map(|phone| {
            let category = category_by_number.get(phone.optional_property("number"));
            let MergeValue::Object(mut entries) = phone else {
                return phone;
            };
            entries.retain(|(key, _)| key != "category");
            if let Some((_, category)) = category {
                entries.push(("category".to_string(), category));
            }
            MergeValue::Object(entries)
        })
        .collect();

    Ok(object(vec![
        ("primaryPhoneNumber", primary_phone_number),
        ("primaryPhoneCountryCode", primary_phone_country_code),
        ("primaryPhoneCallingCode", primary_phone_calling_code),
        ("primaryPhoneCategory", primary_phone_category),
        ("additionalPhones", list_or_null(unique_phones)),
    ]))
}

/// `mergeRelationFieldValuesForDryRunRecord`: a to-many relation unions the related records by `id` (a later
/// record with the same id replaces the earlier one in place); every other relation uses the default rule.
pub fn merge_relation_field_values_for_dry_run_record(
    records_with_values: &[RecordWithValue],
    relation_type: Option<RelationType>,
    priority_record_id: &str,
) -> MergeValue {
    if relation_type == Some(RelationType::OneToMany) {
        // mergeOneToManyRelationArrays: Map<id, relation>, SameValueZero keys
        let mut unique_relations: Vec<(MergeValue, MergeValue)> = Vec::new();
        for record in records_with_values {
            if let MergeValue::Array(relations) = &record.value {
                for relation in relations {
                    let id = relation.optional_property("id");
                    if !id.is_defined() {
                        continue;
                    }
                    match unique_relations
                        .iter_mut()
                        .find(|(key, _)| same_value_zero(key, id))
                    {
                        Some(slot) => slot.1 = relation.clone(),
                        None => unique_relations.push((id.clone(), relation.clone())),
                    }
                }
            }
        }
        return MergeValue::Array(
            unique_relations
                .into_iter()
                .map(|(_, relation)| relation)
                .collect(),
        );
    }
    default_merge_field_value(records_with_values, priority_record_id)
}

/// `mergeFieldValues`: the rule by field type (ARRAY and MULTI_SELECT union, RELATION dry-run union, EMAILS,
/// PHONES, LINKS, CURRENCY and RICH_TEXT by their main part, everything else the default).
pub fn merge_field_values(
    field_type: &FieldType,
    records_with_values: &[RecordWithValue],
    priority_record_id: &str,
    is_dry_run: bool,
    relation_type: Option<RelationType>,
) -> Result<MergeValue, MergeError> {
    match field_type {
        FieldType::Array | FieldType::MultiSelect => merge_array_field_values(records_with_values),
        FieldType::Relation => {
            if is_dry_run {
                Ok(merge_relation_field_values_for_dry_run_record(
                    records_with_values,
                    relation_type,
                    priority_record_id,
                ))
            } else {
                Ok(default_merge_field_value(
                    records_with_values,
                    priority_record_id,
                ))
            }
        }
        FieldType::Emails => merge_emails_field_values(records_with_values, priority_record_id),
        FieldType::Phones => merge_phones_field_values(records_with_values, priority_record_id),
        FieldType::Links => merge_links_field_values(records_with_values, priority_record_id),
        FieldType::Currency | FieldType::RichText => {
            let main_part = if *field_type == FieldType::Currency {
                "amountMicros"
            } else {
                "markdown"
            };
            default_merge_field_value_by(records_with_values, priority_record_id, |value| {
                Ok(has_record_field_value(value.property(main_part)?))
            })
        }
        _ => Ok(default_merge_field_value(
            records_with_values,
            priority_record_id,
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const PRIORITY_RECORD_ID: &str = "priority-record-id";

    fn rec(record_id: &str, value: Value) -> RecordWithValue {
        RecordWithValue {
            value: MergeValue::from(&value),
            record_id: record_id.to_string(),
        }
    }

    fn rec_value(record_id: &str, value: MergeValue) -> RecordWithValue {
        RecordWithValue {
            value,
            record_id: record_id.to_string(),
        }
    }

    fn tagged(value: Result<MergeValue, MergeError>) -> Value {
        value.expect("no error").to_tagged()
    }

    // ---- default-merge-field-value.util.spec.ts: 9 `it` / 9 `expect` ---------------------------------------------

    #[test]
    fn default_should_return_priority_record_value_when_available() {
        let records = [
            rec("1", json!("priority value")),
            rec("2", json!("other value")),
        ];
        assert_eq!(
            default_merge_field_value(&records, "1"),
            MergeValue::String("priority value".into())
        );
    }

    #[test]
    fn default_should_keep_a_date_held_only_by_a_non_priority_record() {
        let date = MergeValue::Date(Some("2026-01-15T10:00:00.000Z".into()));
        let records = [rec("1", Value::Null), rec_value("2", date.clone())];
        assert_eq!(default_merge_field_value(&records, "1"), date);
    }

    #[test]
    fn default_should_fall_back_to_first_record_with_value_when_priority_record_not_found() {
        let records = [
            rec("2", json!("first value")),
            rec("3", json!("second value")),
        ];
        assert_eq!(
            default_merge_field_value(&records, "1"),
            MergeValue::String("first value".into())
        );
    }

    #[test]
    fn default_should_fall_back_to_other_record_when_priority_record_has_null_value() {
        let records = [rec("1", Value::Null), rec("2", json!("fallback value"))];
        assert_eq!(
            default_merge_field_value(&records, "1"),
            MergeValue::String("fallback value".into())
        );
    }

    #[test]
    fn default_should_fall_back_to_other_record_when_priority_record_has_empty_string() {
        let records = [rec("1", json!("")), rec("2", json!("fallback value"))];
        assert_eq!(
            default_merge_field_value(&records, "1"),
            MergeValue::String("fallback value".into())
        );
    }

    #[test]
    fn default_should_fall_back_to_other_record_when_priority_record_has_undefined_value() {
        let records = [
            rec_value("1", MergeValue::Undefined),
            rec("2", json!("fallback value")),
        ];
        assert_eq!(
            default_merge_field_value(&records, "1"),
            MergeValue::String("fallback value".into())
        );
    }

    #[test]
    fn default_should_return_null_when_no_records_exist() {
        assert_eq!(default_merge_field_value(&[], "1"), MergeValue::Null);
    }

    #[test]
    fn default_should_return_null_when_no_record_has_a_value() {
        let records = [rec("1", Value::Null), rec("2", json!(""))];
        assert_eq!(default_merge_field_value(&records, "1"), MergeValue::Null);
    }

    #[test]
    fn default_should_handle_complex_object_values() {
        let records = [
            rec("1", json!({"name": "priority object", "id": 1})),
            rec("2", json!({"name": "fallback object", "id": 2})),
        ];
        assert!(crate::golden::tagged_eq(
            &default_merge_field_value(&records, "1").to_tagged(),
            &json!({"name": "priority object", "id": 1})
        ));
    }

    // ---- merge-field-values.util.spec.ts: 6 `it` / 6 `expect` -----------------------------------------------------

    fn base_records() -> Vec<RecordWithValue> {
        vec![
            rec("record1", json!("value1")),
            rec(PRIORITY_RECORD_ID, json!("value2")),
            rec("record3", json!("value3")),
        ]
    }

    #[test]
    fn merge_should_return_priority_field_value_for_text_fields() {
        let result = merge_field_values(
            &FieldType::Text,
            &base_records(),
            PRIORITY_RECORD_ID,
            false,
            None,
        );
        assert_eq!(tagged(result), json!("value2"));
    }

    #[test]
    fn merge_should_fall_back_to_first_record_with_value_when_priority_record_is_not_found() {
        let records = [
            rec("record1", json!("value1")),
            rec("record3", json!("value3")),
        ];
        let result = merge_field_values(&FieldType::Text, &records, "non-existent-id", false, None);
        assert_eq!(tagged(result), json!("value1"));
    }

    #[test]
    fn merge_should_merge_array_values() {
        let records = [
            rec("record1", json!(["a", "b"])),
            rec(PRIORITY_RECORD_ID, json!(["b", "c"])),
            rec("record3", json!(["c", "d"])),
        ];
        let result =
            merge_field_values(&FieldType::Array, &records, PRIORITY_RECORD_ID, false, None);
        assert_eq!(tagged(result), json!(["a", "b", "c", "d"]));
    }

    #[test]
    fn merge_should_merge_emails_for_emails_field() {
        let records = [
            rec(
                "record1",
                json!({"primaryEmail": "first@example.com", "additionalEmails": ["extra1@example.com"]}),
            ),
            rec(
                PRIORITY_RECORD_ID,
                json!({"primaryEmail": "priority@example.com", "additionalEmails": ["extra2@example.com"]}),
            ),
        ];
        let result = merge_field_values(
            &FieldType::Emails,
            &records,
            PRIORITY_RECORD_ID,
            false,
            None,
        );
        assert_eq!(
            tagged(result),
            json!({
                "primaryEmail": "priority@example.com",
                "additionalEmails": ["first@example.com", "extra1@example.com", "extra2@example.com"]
            })
        );
    }

    #[test]
    fn merge_should_merge_phones_for_phones_field() {
        let phone =
            |number: &str| json!({"number": number, "countryCode": "US", "callingCode": "+1"});
        let records = [
            rec(
                "record1",
                json!({
                    "primaryPhoneNumber": "+11234567890",
                    "primaryPhoneCountryCode": "US",
                    "primaryPhoneCallingCode": "+1",
                    "additionalPhones": [phone("+19876543210")]
                }),
            ),
            rec(
                PRIORITY_RECORD_ID,
                json!({
                    "primaryPhoneNumber": "+14445556666",
                    "primaryPhoneCountryCode": "US",
                    "primaryPhoneCallingCode": "+1",
                    "additionalPhones": [phone("+17778889999")]
                }),
            ),
        ];
        let result = merge_field_values(
            &FieldType::Phones,
            &records,
            PRIORITY_RECORD_ID,
            false,
            None,
        );
        assert_eq!(
            tagged(result),
            json!({
                "primaryPhoneNumber": "+14445556666",
                "primaryPhoneCountryCode": "US",
                "primaryPhoneCallingCode": "+1",
                "primaryPhoneCategory": null,
                "additionalPhones": [phone("+11234567890"), phone("+19876543210"), phone("+17778889999")]
            })
        );
    }

    #[test]
    fn merge_should_merge_links_for_links_field() {
        let records = [
            rec(
                "record1",
                json!({
                    "primaryLinkUrl": "https://first.com",
                    "primaryLinkLabel": "First Link",
                    "secondaryLinks": [{"url": "https://extra1.com", "label": "Extra 1"}]
                }),
            ),
            rec(
                PRIORITY_RECORD_ID,
                json!({
                    "primaryLinkUrl": "https://priority.com",
                    "primaryLinkLabel": "Priority Link",
                    "secondaryLinks": [{"url": "https://extra2.com", "label": "Extra 2"}]
                }),
            ),
        ];
        let result =
            merge_field_values(&FieldType::Links, &records, PRIORITY_RECORD_ID, false, None);
        assert_eq!(
            tagged(result),
            json!({
                "primaryLinkUrl": "https://priority.com",
                "primaryLinkLabel": "Priority Link",
                "secondaryLinks": [
                    {"url": "https://first.com", "label": "First Link"},
                    {"url": "https://extra1.com", "label": "Extra 1"},
                    {"url": "https://extra2.com", "label": "Extra 2"}
                ]
            })
        );
    }

    // ---- own -------------------------------------------------------------------------------------------------------

    #[test]
    fn empty_record_lists_give_upstreams_blank_values() {
        assert_eq!(
            tagged(merge_emails_field_values(&[], "x")),
            json!({"primaryEmail": "", "additionalEmails": null})
        );
        assert_eq!(
            tagged(merge_links_field_values(&[], "x")),
            json!({"primaryLinkUrl": "", "primaryLinkLabel": "", "secondaryLinks": null})
        );
        assert_eq!(
            tagged(merge_phones_field_values(&[], "x")),
            json!({
                "primaryPhoneNumber": "",
                "primaryPhoneCountryCode": "US",
                "primaryPhoneCallingCode": "",
                "additionalPhones": null
            })
        );
    }

    #[test]
    fn links_result_keeps_upstreams_key_order() {
        let records = [rec(
            "a",
            json!({"primaryLinkUrl": "u", "primaryLinkLabel": "l", "secondaryLinks": null}),
        )];
        let result = merge_links_field_values(&records, "a").unwrap();
        let MergeValue::Object(entries) = result else {
            panic!("an object")
        };
        let keys: Vec<&str> = entries.iter().map(|(key, _)| key.as_str()).collect();
        assert_eq!(
            keys,
            ["primaryLinkLabel", "primaryLinkUrl", "secondaryLinks"]
        );
    }

    #[test]
    fn an_invalid_date_has_no_value_and_a_null_record_value_throws_the_v8_type_error() {
        assert!(!has_record_field_value(&MergeValue::Date(None)));
        assert!(has_record_field_value(&MergeValue::Date(Some(
            "2026-01-01T00:00:00.000Z".into()
        ))));
        let error = merge_emails_field_values(&[rec("a", Value::Null)], "a").unwrap_err();
        assert_eq!(error.class, "TypeError");
        assert_eq!(
            error.message,
            "Cannot read properties of null (reading 'primaryEmail')"
        );
        let error = merge_array_field_values(&[rec("a", json!("x"))]).unwrap_err();
        assert_eq!(error.message, "Expected array value but received string");
        assert_eq!(error.class, "Error");
    }

    #[test]
    fn set_semantics_negative_zero_and_references() {
        let records = [
            rec_value("a", MergeValue::Array(vec![MergeValue::Number(-0.0)])),
            rec_value("b", MergeValue::Array(vec![MergeValue::Number(0.0)])),
        ];
        let merged = merge_array_field_values(&records).unwrap();
        // `new Set` stores +0, once
        assert_eq!(merged, MergeValue::Array(vec![MergeValue::Number(0.0)]));
        let MergeValue::Array(items) = merged else {
            panic!()
        };
        assert!(items[0].to_tagged() == json!(0.0) || items[0].to_tagged() == json!(0));
        // two equal-looking objects are two references: both stay
        let records = [rec("a", json!([{"x": 1}, {"x": 1}]))];
        assert!(crate::golden::tagged_eq(
            &tagged(merge_array_field_values(&records)),
            &json!([{"x": 1}, {"x": 1}])
        ));
    }

    #[test]
    fn relation_union_overwrites_in_place_and_skips_ids_that_are_not_defined() {
        let records = [
            rec(
                "a",
                json!([{"id": "1", "n": 1}, {"id": "2"}, {"n": 5}, null, 5]),
            ),
            rec("b", json!([{"id": "1", "n": 2}, {"id": null}])),
        ];
        let merged = merge_relation_field_values_for_dry_run_record(
            &records,
            Some(RelationType::OneToMany),
            "a",
        );
        assert!(crate::golden::tagged_eq(
            &merged.to_tagged(),
            &json!([{"id": "1", "n": 2}, {"id": "2"}])
        ));
    }

    /// The golden test: every row of merge-field-values.json.
    #[test]
    fn golden_merge_field_values() {
        use crate::golden::{self, tag, Outcome};

        let golden = golden::load(include_str!(
            "../../../contract/js-golden/merge-field-values.json"
        ));
        let records_of = |value: &Value| -> Vec<RecordWithValue> {
            value
                .as_array()
                .into_iter()
                .flatten()
                .map(|record| RecordWithValue {
                    value: MergeValue::from_tagged(&record["value"]),
                    record_id: record["recordId"].as_str().unwrap_or_default().to_string(),
                })
                .collect()
        };
        let relation_type_of = |value: Option<&Value>| match value {
            Some(Value::String(code)) => RelationType::from_code(code),
            _ => None,
        };
        let stats = golden::replay("merge-field-values", &golden, |row| {
            let input = &row.input;
            let priority = input["priorityRecordId"].as_str().unwrap_or_default();
            let result: Result<MergeValue, MergeError> =
                match row.function.as_deref().unwrap_or_default() {
                    "hasRecordFieldValue" => Ok(MergeValue::Bool(has_record_field_value(
                        &MergeValue::from_tagged(&input["value"]),
                    ))),
                    "defaultMergeFieldValue" => Ok(default_merge_field_value(
                        &records_of(&input["records"]),
                        priority,
                    )),
                    "mergeArrayFieldValues" => {
                        merge_array_field_values(&records_of(&input["records"]))
                    }
                    "mergeEmailsFieldValues" => {
                        merge_emails_field_values(&records_of(&input["records"]), priority)
                    }
                    "mergeLinksFieldValues" => {
                        merge_links_field_values(&records_of(&input["records"]), priority)
                    }
                    "mergePhonesFieldValues" => {
                        merge_phones_field_values(&records_of(&input["records"]), priority)
                    }
                    "mergeRelationFieldValuesForDryRunRecord" => {
                        Ok(merge_relation_field_values_for_dry_run_record(
                            &records_of(&input["records"]),
                            relation_type_of(input.get("relationType")),
                            priority,
                        ))
                    }
                    "mergeFieldValues" => merge_field_values(
                        &FieldType::from_upstream(input["fieldType"].as_str().unwrap_or_default()),
                        &records_of(&input["records"]),
                        priority,
                        input
                            .get("isDryRun")
                            .and_then(Value::as_bool)
                            .unwrap_or(false),
                        relation_type_of(input.get("relationType")),
                    ),
                    other => return Outcome::Unsupported(format!("function {other:?}")),
                };
            match result {
                Ok(value) => Outcome::Output(value.to_tagged()),
                Err(error) => Outcome::Throws {
                    message: error.message,
                    code: None,
                    user_friendly_message: None,
                },
            }
        });
        // a tag in the input that the value type cannot hold would have panicked in `from_tagged`
        assert!(golden.rows.iter().all(|row| tag(&row.input).is_none()));
        assert_eq!(stats.replayed, 1919);
        assert_eq!(stats.not_expressible, 0);
    }
}
