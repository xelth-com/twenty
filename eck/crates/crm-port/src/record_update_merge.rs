//! Q-031 `record_update_merge`: overlaying update values onto records, and matching the records of an update event.
//!
//! Ports `packages/twenty-server/src/engine/twenty-orm/utils/merge-records-with-update-values.util.ts`:
//! `mergeRecordWithUpdateValues` -> [`merge_record_with_update_values`], `mergeRecordsWithUpdateValues` ->
//! [`merge_records_with_update_values`], `getUpdateEventRecords` -> [`get_update_event_records`]
//! (`getConcreteUpdateValues` is the private [`get_concrete_update_values`]).
//!
//! Values are [`MergeValue`] (Q-030): JSON plus `undefined`, `NaN` / `-0`, a `Date` and a FUNCTION value, which is
//! what `typeof value !== 'function'` needs - the queue's "no JSON equivalent, drop the filter" is not needed, the
//! spec case "ignores raw SQL function values" is ported with a real function value. Upstream's records are
//! `ObjectLiteral`s; here they are [`MergeValue`]s too, and the functions return NEW values (a record that is
//! returned unchanged comes back as an equal value; upstream returns the same reference, which the spec case
//! "returns the original record when values are missing" asserts with `toBe`: ported as value equality, see doubts).
//!
//! JS semantics reproduced (golden rows of `record-update-merge.json`): `Object.entries(x)` throws V8's
//! `Cannot convert undefined or null to object` for `null` / `undefined`, lists the index keys of an array or a
//! string, nothing for a number, boolean, Date or function; `{ ...x }` of `null` / `undefined` is `{}`; the key
//! order of a new object is JS's own-key order (array-index keys ascending first, then insertion order), an
//! assignment to an existing key keeps its position; `values[index] ?? values[0]` falls back on `null` AND
//! `undefined`; `record.id` of `null` / `undefined` throws `Cannot read properties of null (reading 'id')`;
//! `isNonEmptyString` is a string with length above 0 (`@sniptt/guards` `build/guards/convenience.js:14`); a `Map`
//! keyed by id keeps the first position and the last value.
//!
//! Not covered: a string whose characters are outside the BMP used as `values` or as a record (its
//! `Object.entries` would hold lone surrogates; here one entry per character).

use crate::js_inspect::array_index;
use crate::merge_field_values::{MergeError, MergeValue, UNDEFINED};

fn type_error(message: &str) -> MergeError {
    MergeError {
        class: "TypeError",
        message: message.to_string(),
    }
}

/// `Object.entries(value)`.
pub(crate) fn own_entries(value: &MergeValue) -> Result<Vec<(String, MergeValue)>, MergeError> {
    match value {
        MergeValue::Undefined | MergeValue::Null => {
            Err(type_error("Cannot convert undefined or null to object"))
        }
        MergeValue::Object(entries) => Ok(entries.clone()),
        MergeValue::Array(items) => Ok(items
            .iter()
            .enumerate()
            .map(|(index, item)| (index.to_string(), item.clone()))
            .collect()),
        MergeValue::String(text) => Ok(text
            .chars()
            .enumerate()
            .map(|(index, c)| (index.to_string(), MergeValue::String(c.to_string())))
            .collect()),
        MergeValue::Bool(_)
        | MergeValue::Number(_)
        | MergeValue::Date(_)
        | MergeValue::Function => Ok(Vec::new()),
    }
}

/// The own keys of `{ ...value }`: nothing for `null` / `undefined`.
pub(crate) fn spread_entries(value: &MergeValue) -> Vec<(String, MergeValue)> {
    match value {
        MergeValue::Undefined | MergeValue::Null => Vec::new(),
        other => own_entries(other).unwrap_or_default(),
    }
}

/// A new object from entries assigned in turn: an existing key is overwritten in place, and the own-key order is
/// array-index keys ascending first, then insertion order.
pub(crate) fn build_object(assignments: Vec<(String, MergeValue)>) -> MergeValue {
    let mut entries: Vec<(String, MergeValue)> = Vec::new();
    for (key, value) in assignments {
        match entries.iter_mut().find(|(existing, _)| *existing == key) {
            Some(slot) => slot.1 = value,
            None => entries.push((key, value)),
        }
    }
    entries.sort_by_key(|(key, _)| array_index(key).map_or((1u8, 0u32), |n| (0, n)));
    MergeValue::Object(entries)
}

/// `getConcreteUpdateValues`: the entries of `values` that are not functions.
fn get_concrete_update_values(
    values: &MergeValue,
) -> Result<Vec<(String, MergeValue)>, MergeError> {
    Ok(own_entries(values)?
        .into_iter()
        .filter(|(_, value)| !matches!(value, MergeValue::Function))
        .collect())
}

fn overlay(record: &MergeValue, concrete: &[(String, MergeValue)]) -> MergeValue {
    let mut assignments = spread_entries(record);
    assignments.extend(concrete.iter().cloned());
    build_object(assignments)
}

/// `mergeRecordWithUpdateValues`: the record itself when `values` is `undefined`, else `{ ...record, ...concrete }`.
pub fn merge_record_with_update_values(
    record: &MergeValue,
    values: &MergeValue,
) -> Result<MergeValue, MergeError> {
    if matches!(values, MergeValue::Undefined) {
        return Ok(record.clone());
    }
    Ok(overlay(record, &get_concrete_update_values(values)?))
}

/// `mergeRecordsWithUpdateValues`: one values object for every record, or (an array) the entry at the record's
/// index with a fallback on the first entry.
pub fn merge_records_with_update_values(
    records: &[MergeValue],
    values: &MergeValue,
) -> Result<Vec<MergeValue>, MergeError> {
    let MergeValue::Array(values_list) = values else {
        let concrete = get_concrete_update_values(values)?;
        return Ok(records
            .iter()
            .map(|record| overlay(record, &concrete))
            .collect());
    };
    records
        .iter()
        .enumerate()
        .map(|(index, record)| {
            let at_index = values_list
                .get(index)
                .filter(|value| value.is_defined())
                .or_else(|| values_list.first())
                .unwrap_or(&UNDEFINED);
            merge_record_with_update_values(record, at_index)
        })
        .collect()
}

fn id_of(record: &MergeValue) -> Result<Option<&str>, MergeError> {
    Ok(match record.property("id")? {
        MergeValue::String(text) if !text.is_empty() => Some(text.as_str()),
        _ => None,
    })
}

/// `getUpdateEventRecords`: for each record before the write the record after it with the same id, else (a
/// record without a usable id) the record after it at the same index, else the record before.
pub fn get_update_event_records(
    records_before: &[MergeValue],
    records_after: &[MergeValue],
) -> Result<Vec<MergeValue>, MergeError> {
    // new Map(recordsAfter.filter(id is a non-empty string).map(record => [record.id, record]))
    let mut after_by_id: Vec<(&str, &MergeValue)> = Vec::new();
    for record in records_after {
        if let Some(id) = id_of(record)? {
            match after_by_id.iter_mut().find(|(existing, _)| *existing == id) {
                Some(slot) => slot.1 = record,
                None => after_by_id.push((id, record)),
            }
        }
    }
    let mut out = Vec::with_capacity(records_before.len());
    for (index, record_before) in records_before.iter().enumerate() {
        let chosen = match id_of(record_before)? {
            Some(id) => after_by_id
                .iter()
                .find(|(existing, _)| *existing == id)
                .map(|(_, record)| *record),
            None => records_after
                .get(index)
                .filter(|record| record.is_defined()),
        };
        out.push(chosen.unwrap_or(record_before).clone());
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::golden::tagged_eq;
    use serde_json::{json, Value};

    fn mv(value: Value) -> MergeValue {
        MergeValue::from(&value)
    }

    fn list(value: Value) -> Vec<MergeValue> {
        match mv(value) {
            MergeValue::Array(items) => items,
            other => panic!("not an array: {other:?}"),
        }
    }

    fn tagged_list(values: Vec<MergeValue>) -> Value {
        Value::Array(values.iter().map(MergeValue::to_tagged).collect())
    }

    fn undefined_property(name: &str) -> (String, MergeValue) {
        (name.to_string(), MergeValue::Undefined)
    }

    // ---- merge-records-with-update-values.util.spec.ts: 7 `it` / 7 `expect` --------------------------------------

    #[test]
    fn merges_shared_concrete_values_into_every_record() {
        let records = list(json!([
            {"id": "first", "name": "First"},
            {"id": "second", "name": "Second"}
        ]));
        // { name: 'Updated', optionalValue: undefined }
        let values = MergeValue::Object(vec![
            ("name".into(), MergeValue::String("Updated".into())),
            undefined_property("optionalValue"),
        ]);
        let merged = merge_records_with_update_values(&records, &values).unwrap();
        // toEqual treats an undefined property like an absent one, and so does the tagged comparison
        let expected = json!([
            {"id": "first", "name": "Updated", "optionalValue": {"$js": "undefined"}},
            {"id": "second", "name": "Updated", "optionalValue": {"$js": "undefined"}}
        ]);
        assert!(tagged_eq(&tagged_list(merged), &expected));
    }

    #[test]
    fn ignores_raw_sql_function_values() {
        let record =
            mv(json!({"id": "first", "name": "First", "computedValue": "Persisted value"}));
        let values = MergeValue::Object(vec![
            ("name".into(), MergeValue::String("Updated".into())),
            ("computedValue".into(), MergeValue::Function),
        ]);
        let merged = merge_record_with_update_values(&record, &values).unwrap();
        assert_eq!(
            merged.to_tagged(),
            json!({"id": "first", "name": "Updated", "computedValue": "Persisted value"})
        );
    }

    #[test]
    fn uses_values_at_the_matching_record_index() {
        let records = list(json!([
            {"id": "first", "name": "First"},
            {"id": "second", "name": "Second"}
        ]));
        let values = mv(json!([{"name": "First updated"}, {"name": "Second updated"}]));
        let merged = merge_records_with_update_values(&records, &values).unwrap();
        assert_eq!(
            tagged_list(merged),
            json!([
                {"id": "first", "name": "First updated"},
                {"id": "second", "name": "Second updated"}
            ])
        );
    }

    #[test]
    fn falls_back_to_the_first_values_entry_when_an_index_is_missing() {
        let records = list(json!([
            {"id": "first", "name": "First"},
            {"id": "second", "name": "Second"}
        ]));
        let values = mv(json!([{"name": "Updated"}]));
        let merged = merge_records_with_update_values(&records, &values).unwrap();
        assert_eq!(
            tagged_list(merged),
            json!([
                {"id": "first", "name": "Updated"},
                {"id": "second", "name": "Updated"}
            ])
        );
    }

    #[test]
    fn returns_the_original_record_when_values_are_missing() {
        // upstream asserts `toBe(record)` (the same reference); a value type has no identity: equality
        let record = mv(json!({"id": "first", "name": "First"}));
        let merged = merge_record_with_update_values(&record, &MergeValue::Undefined).unwrap();
        assert_eq!(merged, record);
    }

    #[test]
    fn matches_post_write_records_to_pre_write_records_by_id() {
        let before = list(json!([
            {"id": "first", "name": "First before"},
            {"id": "second", "name": "Second before"}
        ]));
        let after = list(json!([
            {"id": "second", "name": "Second after"},
            {"id": "first", "name": "First after"}
        ]));
        assert_eq!(
            tagged_list(get_update_event_records(&before, &after).unwrap()),
            json!([
                {"id": "first", "name": "First after"},
                {"id": "second", "name": "Second after"}
            ])
        );
    }

    #[test]
    fn falls_back_to_the_pre_write_record_when_the_post_write_read_is_stale() {
        let before = list(json!([
            {"id": "first", "name": "First before"},
            {"id": "second", "name": "Second before"}
        ]));
        let after = list(json!([{"id": "first", "name": "First after"}]));
        assert_eq!(
            tagged_list(get_update_event_records(&before, &after).unwrap()),
            json!([
                {"id": "first", "name": "First after"},
                {"id": "second", "name": "Second before"}
            ])
        );
    }

    // ---- own -------------------------------------------------------------------------------------------------------

    #[test]
    fn key_order_is_js_own_key_order_and_an_overwrite_keeps_its_position() {
        let record = mv(json!({"b": 1, "a": 2}));
        let values = mv(json!({"1": "x", "a": 3, "0": "y"}));
        let merged = merge_record_with_update_values(&record, &values).unwrap();
        let MergeValue::Object(entries) = merged else {
            panic!("an object")
        };
        let keys: Vec<&str> = entries.iter().map(|(key, _)| key.as_str()).collect();
        assert_eq!(keys, ["0", "1", "b", "a"]);
        assert_eq!(entries[3].1, MergeValue::Number(3.0));
    }

    #[test]
    fn null_and_undefined_values_and_records_follow_v8() {
        let record = mv(json!({"a": 1}));
        let error = merge_record_with_update_values(&record, &MergeValue::Null).unwrap_err();
        assert_eq!(error.message, "Cannot convert undefined or null to object");
        assert_eq!(error.class, "TypeError");
        // the shared-values path throws even when there is no record
        assert!(merge_records_with_update_values(&[], &MergeValue::Null).is_err());
        // a null record spreads to {}
        let merged = merge_record_with_update_values(&MergeValue::Null, &record).unwrap();
        assert!(tagged_eq(&merged.to_tagged(), &json!({"a": 1})));
        // an empty values array leaves every record as it is
        let records = list(json!([{"a": 1}]));
        let merged = merge_records_with_update_values(&records, &mv(json!([]))).unwrap();
        assert_eq!(merged, records);
        // a null record before the write: `record.id` throws
        let error = get_update_event_records(&[MergeValue::Null], &[]).unwrap_err();
        assert_eq!(
            error.message,
            "Cannot read properties of null (reading 'id')"
        );
    }

    #[test]
    fn short_inputs_do_not_panic() {
        assert!(get_update_event_records(&[], &[]).unwrap().is_empty());
        let before = list(json!([{"n": 1}, {"n": 2}]));
        let merged = get_update_event_records(&before, &[]).unwrap();
        assert_eq!(merged, before);
        let merged = merge_records_with_update_values(&before, &mv(json!([{"n": 9}]))).unwrap();
        assert!(tagged_eq(
            &tagged_list(merged),
            &json!([{"n": 9}, {"n": 9}])
        ));
    }

    /// The golden test: every row of record-update-merge.json.
    #[test]
    fn golden_record_update_merge() {
        use crate::golden::{self, Outcome};

        let golden = golden::load(include_str!(
            "../../../contract/js-golden/record-update-merge.json"
        ));
        let one = |value: &Value| MergeValue::from_tagged(value);
        let many = |value: &Value| -> Vec<MergeValue> {
            match MergeValue::from_tagged(value) {
                MergeValue::Array(items) => items,
                other => panic!("not an array: {other:?}"),
            }
        };
        let stats = golden::replay("record-update-merge", &golden, |row| {
            let input = &row.input;
            let result: Result<Value, MergeError> =
                match row.function.as_deref().unwrap_or_default() {
                    "mergeRecordWithUpdateValues" => merge_record_with_update_values(
                        &one(&input["record"]),
                        &one(&input["values"]),
                    )
                    .map(|value| value.to_tagged()),
                    "mergeRecordsWithUpdateValues" => merge_records_with_update_values(
                        &many(&input["records"]),
                        &one(&input["values"]),
                    )
                    .map(tagged_list),
                    "getUpdateEventRecords" => get_update_event_records(
                        &many(&input["recordsBefore"]),
                        &many(&input["recordsAfter"]),
                    )
                    .map(tagged_list),
                    other => return Outcome::Unsupported(format!("function {other:?}")),
                };
            match result {
                Ok(value) => Outcome::Output(value),
                Err(error) => Outcome::Throws {
                    message: error.message,
                    code: None,
                    user_friendly_message: None,
                },
            }
        });
        assert_eq!(stats.replayed, 512);
        assert_eq!(stats.not_expressible, 0);
    }
}
