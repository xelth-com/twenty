//! Q-026 `record_position`: the pure core of `RecordPositionService`.
//!
//! Ports, from `packages/twenty-server/src/engine/core-modules/record-position/services/record-position.service.ts`:
//! `buildRecordPosition` -> [`build_record_position`], `overridePositionOnRecords` ->
//! [`override_position_on_records`], and `sanitizeNumber`
//! (`packages/twenty-server/src/engine/utils/sanitize-number.utli.ts`) -> [`sanitize_number`].
//! `findByPosition`, `updatePosition`, `findMinPosition` and `findMaxPosition` talk to the database
//! and are not ported: the two queries become parameters, as the raw `repository.minimum('position')`
//! / `maximum('position')` result (`None` = `null` / `undefined`; a `NaN` is turned into `null` by
//! [`sanitize_number`] exactly as upstream does).
//!
//! No upstream spec exists for this service (`no upstream tests`); the check is
//! `record-position.json`: the REAL service class run against a stub ORM manager whose repository
//! returns the configured minimum / maximum (see `tools/gen_part2_position.js`).
//!
//! Behaviour kept as written (all pinned by the golden rows):
//! - the returned array is REORDERED: records that need the first position, then those that need the
//!   last, then those with a number, then the untouched ones; callers must not rely on the input order;
//! - upstream mutates the records in place; here new values are returned ([`JsTree`], which can hold
//!   the `Infinity` / `-0` that an `Infinity` minimum produces);
//! - a record whose `position` is a number (of any value) keeps it and its number also bounds the
//!   computed positions of the other groups (`Math.min(...positions, fallback)` / `Math.max`);
//!   `position: null`, `true`, `''`, `'x'`, an array... are left alone, `undefined` (key absent) is
//!   backfilled to the first position only when `shouldBackfillPositionIfUndefined`;
//! - `Math.min` / `Math.max` of the numbers: no NaN can reach them (`NaN` positions are filtered with
//!   `isNumber`, a NaN fallback is replaced by 1); `Math.min(0, -0)` is `-0`, `Math.max(0, -0)` is
//!   `0` ([`js_min`] / [`js_max`] spell it out: Rust's `f64::min` is unspecified for signed zeros);
//! - the arithmetic order is `(min - index) - 1` and `(max + index) + 1`, kept for floating point.
//!
//! Not covered: a record that is not a JSON object (upstream would throw on `null.position`), an
//! `index` that is not a number (typed `number | undefined`: `undefined` is the default 0).
//! `isNumber` is `typeof term === 'number' && !Number.isNaN(term)` (@sniptt/guards
//! build/guards/primitives.js:13).

use crate::js::JsValue;
use crate::js_inspect::JsTree;
use serde_json::Value;

/// `sanitizeNumber`: `null` for `null`, `undefined` and `NaN`, else the number.
pub fn sanitize_number(value: Option<f64>) -> Option<f64> {
    value.filter(|number| !number.is_nan())
}

/// `Math.min(a, b)` for non-NaN numbers: `-0` is smaller than `0`.
fn js_min(a: f64, b: f64) -> f64 {
    if a < b || (a == b && a.is_sign_negative()) {
        a
    } else {
        b
    }
}

/// `Math.max(a, b)` for non-NaN numbers: `0` is larger than `-0`.
fn js_max(a: f64, b: f64) -> f64 {
    if a > b || (a == b && a.is_sign_positive()) {
        a
    } else {
        b
    }
}

/// `buildRecordPosition({ value, index })`: a number (not NaN) is kept; `'first'` is the existing
/// minimum minus `index` minus 1 (1 when the table is empty); anything else, `'last'` included, is the
/// existing maximum plus `index` plus 1 (1 when empty). `index` defaults to 0 upstream.
pub fn build_record_position(
    value: JsValue<'_>,
    index: f64,
    existing_min: Option<f64>,
    existing_max: Option<f64>,
) -> f64 {
    if let JsValue::Number(number) = value {
        if !number.is_nan() {
            return number;
        }
    }
    if value == JsValue::String("first") {
        return match sanitize_number(existing_min) {
            Some(min) => min - index - 1.0,
            None => 1.0,
        };
    }
    match sanitize_number(existing_max) {
        Some(max) => max + index + 1.0,
        None => 1.0,
    }
}

/// The `position` of a record as the classification of `overridePositionOnRecords` sees it.
enum Group {
    Last,
    Number(f64),
    First,
    Untouched,
}

fn group_of(record: &Value, should_backfill_position_if_undefined: bool) -> Group {
    match record.get("position") {
        Some(Value::String(text)) if text == "last" => Group::Last,
        Some(Value::Number(number)) => Group::Number(number.as_f64().unwrap_or(f64::NAN)),
        Some(Value::String(text)) if text == "first" => Group::First,
        None if should_backfill_position_if_undefined => Group::First,
        _ => Group::Untouched,
    }
}

/// `record` as a JS object with its `position` set (replaced in place, or added at the end).
fn with_position(record: &Value, position: f64) -> JsTree {
    let mut tree = JsTree::from(record);
    if let JsTree::Object(entries) = &mut tree {
        match entries.iter_mut().find(|(key, _)| key == "position") {
            Some(slot) => slot.1 = JsTree::Number(position),
            None => entries.push(("position".to_string(), JsTree::Number(position))),
        }
    }
    tree
}

/// `overridePositionOnRecords`: gives `'first'` / backfilled records positions below the minimum and
/// `'last'` records positions above the maximum, returning the records reordered (see the module doc).
/// `position_field_id` is `objectMetadata.fieldIdByName['position']`: when it is missing (`undefined`
/// or `null`) the records come back as they are. `existing_min` / `existing_max` are the raw results
/// of the two database queries.
pub fn override_position_on_records(
    partial_record_inputs: &[Value],
    position_field_id: Option<&Value>,
    should_backfill_position_if_undefined: bool,
    existing_min: Option<f64>,
    existing_max: Option<f64>,
) -> Vec<JsTree> {
    // `if (!isDefined(positionFieldId)) return partialRecordInputs`
    if matches!(position_field_id, None | Some(Value::Null)) {
        return partial_record_inputs.iter().map(JsTree::from).collect();
    }

    let mut first: Vec<&Value> = Vec::new();
    let mut last: Vec<&Value> = Vec::new();
    let mut numbered: Vec<&Value> = Vec::new();
    let mut untouched: Vec<&Value> = Vec::new();
    let mut numeric_positions: Vec<f64> = Vec::new();
    for record in partial_record_inputs {
        match group_of(record, should_backfill_position_if_undefined) {
            Group::Last => last.push(record),
            Group::Number(number) => {
                numbered.push(record);
                // `.filter(position => isNumber(position) && !Number.isNaN(position))`
                if !number.is_nan() {
                    numeric_positions.push(number);
                }
            }
            Group::First => first.push(record),
            Group::Untouched => untouched.push(record),
        }
    }

    // calculatePosition(mathOperation, existingPosition)
    let calculate_position = |math_operation: fn(f64, f64) -> f64, existing: Option<f64>| -> f64 {
        let fallback = sanitize_number(existing).unwrap_or(1.0);
        match numeric_positions.split_first() {
            None => fallback,
            // Math.min(...positions, fallback)
            Some((head, tail)) => math_operation(
                tail.iter().fold(*head, |acc, p| math_operation(acc, *p)),
                fallback,
            ),
        }
    };

    let mut result: Vec<JsTree> = Vec::with_capacity(partial_record_inputs.len());
    if !first.is_empty() {
        let min_position = calculate_position(js_min, existing_min);
        for (index, record) in first.iter().enumerate() {
            result.push(with_position(record, min_position - index as f64 - 1.0));
        }
    }
    if !last.is_empty() {
        let max_position = calculate_position(js_max, existing_max);
        for (index, record) in last.iter().enumerate() {
            result.push(with_position(record, max_position + index as f64 + 1.0));
        }
    }
    result.extend(numbered.into_iter().map(JsTree::from));
    result.extend(untouched.into_iter().map(JsTree::from));
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Map};

    fn positions(records: &[JsTree]) -> Vec<Option<f64>> {
        records
            .iter()
            .map(|record| match record {
                JsTree::Object(entries) => {
                    entries
                        .iter()
                        .find_map(|(key, value)| match (key.as_str(), value) {
                            ("position", JsTree::Number(number)) => Some(*number),
                            _ => None,
                        })
                }
                _ => None,
            })
            .collect()
    }

    // ---- buildRecordPosition (no upstream spec: written from the code, see the golden replay) ------

    #[test]
    fn build_keeps_a_number_value() {
        assert_eq!(
            build_record_position(JsValue::Number(7.5), 3.0, Some(1.0), Some(2.0)),
            7.5
        );
        assert_eq!(
            build_record_position(JsValue::Number(f64::INFINITY), 0.0, None, None),
            f64::INFINITY
        );
    }

    #[test]
    fn build_first_is_min_minus_index_minus_one_or_one_when_empty() {
        assert_eq!(
            build_record_position(JsValue::String("first"), 0.0, Some(5.0), Some(9.0)),
            4.0
        );
        assert_eq!(
            build_record_position(JsValue::String("first"), 2.0, Some(5.0), None),
            2.0
        );
        assert_eq!(
            build_record_position(JsValue::String("first"), 2.0, None, Some(9.0)),
            1.0
        );
        // a NaN minimum is sanitized to null
        assert_eq!(
            build_record_position(JsValue::String("first"), 2.0, Some(f64::NAN), None),
            1.0
        );
    }

    #[test]
    fn build_anything_else_is_max_plus_index_plus_one_or_one_when_empty() {
        for value in [
            JsValue::String("last"),
            JsValue::String("x"),
            JsValue::Undefined,
            JsValue::Null,
            JsValue::Number(f64::NAN),
            JsValue::Bool(true),
        ] {
            assert_eq!(
                build_record_position(value, 1.0, Some(5.0), Some(9.0)),
                11.0
            );
            assert_eq!(build_record_position(value, 1.0, Some(5.0), None), 1.0);
        }
    }

    // ---- overridePositionOnRecords ---------------------------------------------------------------

    #[test]
    fn override_without_a_position_field_returns_the_records_as_they_are() {
        let records = [json!({"position": "first"}), json!({})];
        for field in [None, Some(Value::Null)] {
            let result =
                override_position_on_records(&records, field.as_ref(), true, Some(5.0), Some(9.0));
            assert_eq!(
                result,
                vec![JsTree::from(&records[0]), JsTree::from(&records[1])]
            );
        }
    }

    #[test]
    fn override_reorders_first_last_numeric_untouched() {
        let field = json!("posId");
        let records = [
            json!({"id": "u", "position": null}),
            json!({"id": "n", "position": 3}),
            json!({"id": "l", "position": "last"}),
            json!({"id": "f", "position": "first"}),
            json!({"id": "b"}),
        ];
        let result =
            override_position_on_records(&records, Some(&field), true, Some(5.0), Some(9.0));
        let ids: Vec<&str> = result
            .iter()
            .map(|r| match r {
                JsTree::Object(e) => match &e.iter().find(|(k, _)| k == "id").unwrap().1 {
                    JsTree::String(s) => s.as_str(),
                    _ => "",
                },
                _ => "",
            })
            .collect();
        // first group in input order (f, then the backfilled b), then last, number, untouched
        assert_eq!(ids, ["f", "b", "l", "n", "u"]);
        // the number 3 bounds the first group: min(3, 5) = 3 -> 2, 1; the last group: max(3, 9) = 9 -> 10
        assert_eq!(
            positions(&result),
            vec![Some(2.0), Some(1.0), Some(10.0), Some(3.0), None]
        );
    }

    #[test]
    fn override_backfills_undefined_only_when_asked() {
        let field = json!("p");
        let records = [json!({"id": "a"})];
        let with = override_position_on_records(&records, Some(&field), true, None, None);
        assert_eq!(positions(&with), vec![Some(0.0)]); // fallback 1: 1 - 0 - 1
        let without = override_position_on_records(&records, Some(&field), false, None, None);
        assert_eq!(positions(&without), vec![None]);
    }

    #[test]
    fn override_uses_one_as_the_fallback_for_an_empty_table_and_sanitizes_nan() {
        let field = json!("p");
        let records = [json!({"position": "last"}), json!({"position": "last"})];
        let result = override_position_on_records(
            &records,
            Some(&field),
            false,
            Some(f64::NAN),
            Some(f64::NAN),
        );
        assert_eq!(positions(&result), vec![Some(2.0), Some(3.0)]);
    }

    #[test]
    fn math_min_and_max_order_signed_zeros_like_js() {
        assert!(js_min(0.0, -0.0).is_sign_negative());
        assert!(js_min(-0.0, 0.0).is_sign_negative());
        assert!(js_max(0.0, -0.0).is_sign_positive());
        assert!(js_max(-0.0, 0.0).is_sign_positive());
        assert_eq!(js_min(1.0, 2.0), 1.0);
        assert_eq!(js_max(1.0, 2.0), 2.0);
    }

    #[test]
    fn empty_and_single_record_lists_never_panic() {
        let field = json!("p");
        assert!(override_position_on_records(&[], Some(&field), true, None, None).is_empty());
        assert_eq!(
            override_position_on_records(&[json!({})], Some(&field), true, Some(1.0), None).len(),
            1
        );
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
    fn golden_record_position() {
        use crate::golden::{self, as_f64_tagged, clean, js_value_of, tag, Outcome};

        let golden = golden::load(include_str!(
            "../../../contract/js-golden/record-position.json"
        ));
        let stats = golden::replay("record-position", &golden, |row| {
            // the stub repository's result: null / undefined / a number
            let db = |key: &str| -> Option<f64> {
                match row.input.get(key) {
                    None => None,
                    Some(value) if value.is_null() || tag(value) == Some("undefined") => None,
                    Some(value) => as_f64_tagged(value),
                }
            };
            let (min, max) = (db("min"), db("max"));
            match row.function.as_deref().unwrap_or_default() {
                "buildRecordPosition" => {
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
                    let index = row
                        .input
                        .get("index")
                        .and_then(as_f64_tagged)
                        .unwrap_or(0.0);
                    Outcome::Output(golden::num(build_record_position(value, index, min, max)))
                }
                "overridePositionOnRecords" => {
                    let records = match clean(&row.input["records"]) {
                        Ok(Some(Value::Array(records))) => records,
                        _ => return Outcome::Unsupported("records".into()),
                    };
                    let field = match row.input.get("positionFieldId") {
                        None => None,
                        Some(value) if tag(value) == Some("undefined") => None,
                        Some(value) => Some(value.clone()),
                    };
                    let backfill = row.input["backfill"].as_bool().unwrap_or(false);
                    let result =
                        override_position_on_records(&records, field.as_ref(), backfill, min, max);
                    Outcome::Output(Value::Array(result.iter().map(tagged).collect()))
                }
                other => Outcome::Unsupported(format!("function {other:?}")),
            }
        });
        assert_eq!(stats.replayed, 2253);
    }
}
