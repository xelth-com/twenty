//! Q-053 `metadata_filter_items`: in-memory evaluation of the metadata API's filter objects over a list.
//!
//! Ports (under `packages/twenty-server/src/engine/metadata-modules/pagination/utils/`):
//! `apply-metadata-filter-to-items.util.ts` -> [`apply_metadata_filter_to_items`] (and its private
//! `matchesMetadataComparison`, `matchesSqlLikePattern`) and `normalize-metadata-filter-comparison.util.ts` ->
//! [`normalize_metadata_filter_comparison`]. The query-builder variant (`apply-metadata-filter-to-query-builder`)
//! emits TypeORM and is not ported.
//!
//! JavaScript behaviour reproduced (each pinned by `golden_tail_metadata_filter`, 1487 rows of the real function):
//! - `Object.entries(filter)` order: integer-like keys first ([`crate::tail_support::object_entries_in_js_order`]);
//! - string `<`, `>`: UTF-16 code unit order ([`crate::tail_support::js_string_cmp`]);
//! - `toLowerCase` on operands, values and patterns: `str::to_lowercase` (Unicode, final sigma contextual in both;
//!   rows with `İ`, `Σ`, `ς`, `ǅ`, `ß`, combining marks and emoji);
//! - the LIKE matcher is upstream's regular expression `^<escaped pattern with % -> .* and _ -> .>$` WITHOUT the `s`
//!   or `u` flag: `.` is one UTF-16 code unit that is not a line terminator (`\n`, `\r`, U+2028, U+2029), so `_`
//!   matches half of an emoji and `%` never crosses a newline. Rust form: a matcher over UTF-16 units, not a
//!   regex translation (regex: `.` here would also match `\r`, U+2028, U+2029 and whole code points).
//! - `===` / `includes` between JSON values: strict equality (strings, numbers, booleans, null; arrays and objects
//!   are never equal), see [`js_strict_equals`].
//!
//! Out of contract (the GraphQL input types guarantee it upstream; the polyfill-free JS would throw a `TypeError`):
//! operand values that are not strings / string arrays / booleans, an `and` / `or` that is not an array, non-string
//! operands under a `uuid` column. They are NOT in the golden rows; this port returns an error with a JS-like
//! message for them instead of a result.

use crate::port_errors::PortError;
use crate::tail_support::{js_string_cmp, object_entries_in_js_order};
use serde_json::{Map, Value};
use std::cmp::Ordering;
use std::collections::HashMap;

/// `MetadataFilterColumn`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MetadataFilterColumn {
    Uuid {
        column: String,
    },
    Boolean {
        column: String,
        /// `invertBooleanValues?: true`
        invert_boolean_values: bool,
    },
}

impl MetadataFilterColumn {
    pub fn column(&self) -> &str {
        match self {
            MetadataFilterColumn::Uuid { column } => column,
            MetadataFilterColumn::Boolean { column, .. } => column,
        }
    }

    /// Read a column spec from its JSON form (`{column, type, invertBooleanValues?}`).
    pub fn from_json(value: &Value) -> Option<MetadataFilterColumn> {
        let column = value.get("column")?.as_str()?.to_string();
        match value.get("type")?.as_str()? {
            "uuid" => Some(MetadataFilterColumn::Uuid { column }),
            "boolean" => Some(MetadataFilterColumn::Boolean {
                column,
                invert_boolean_values: value
                    .get("invertBooleanValues")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false),
            }),
            _ => None,
        }
    }
}

fn user_input_error(message: impl Into<String>) -> PortError {
    PortError::UserInputError(message.into())
}

/// `===` of two JSON values as JavaScript sees them.
pub fn js_strict_equals(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Null, Value::Null) => true,
        (Value::Bool(x), Value::Bool(y)) => x == y,
        (Value::String(x), Value::String(y)) => x == y,
        (Value::Number(x), Value::Number(y)) => x.as_f64() == y.as_f64(),
        // distinct arrays / objects are never `===`
        _ => false,
    }
}

/// `matchesSqlLikePattern(value, pattern)`: see the module documentation.
fn matches_sql_like_pattern(value: &str, pattern: &str) -> bool {
    fn is_line_terminator(unit: u16) -> bool {
        matches!(unit, 0x000A | 0x000D | 0x2028 | 0x2029)
    }
    let value: Vec<u16> = value.encode_utf16().collect();
    let pattern: Vec<u16> = pattern.encode_utf16().collect();
    // dp[j]: pattern[..i] matches value[..j]
    let mut previous = vec![false; value.len() + 1];
    previous[0] = true;
    for &p in &pattern {
        let mut current = vec![false; value.len() + 1];
        if p == u16::from(b'%') {
            // `.*`: any run of non-terminators
            current[0] = previous[0];
            for j in 1..=value.len() {
                current[j] = previous[j] || (current[j - 1] && !is_line_terminator(value[j - 1]));
            }
        } else {
            for j in 1..=value.len() {
                let unit = value[j - 1];
                let unit_matches = if p == u16::from(b'_') {
                    !is_line_terminator(unit)
                } else {
                    unit == p
                };
                current[j] = previous[j - 1] && unit_matches;
            }
        }
        previous = current;
    }
    previous[value.len()]
}

fn invert_boolean_comparison_value(value: Option<&Value>) -> Option<Value> {
    match value {
        Some(Value::Bool(b)) => Some(Value::Bool(!b)),
        other => other.cloned(),
    }
}

const LOWERCASED_SCALAR_OPERANDS: [&str; 10] = [
    "eq", "neq", "gt", "gte", "lt", "lte", "like", "notLike", "iLike", "notILike",
];

/// `normalizeMetadataFilterComparison({ comparison, column })`.
pub fn normalize_metadata_filter_comparison(
    comparison: &Map<String, Value>,
    column: &MetadataFilterColumn,
) -> Result<Map<String, Value>, PortError> {
    let mut normalized = comparison.clone();

    if let MetadataFilterColumn::Boolean {
        invert_boolean_values: true,
        ..
    } = column
    {
        // `normalizedComparison.is = invert(comparison.is)`: assigns even `undefined` (key stays with `undefined`,
        // which is the same as absent for every reader below)
        for key in ["is", "isNot"] {
            match invert_boolean_comparison_value(comparison.get(key)) {
                Some(v) => {
                    normalized.insert(key.to_string(), v);
                }
                None => {
                    normalized.shift_remove(key);
                }
            }
        }
    }

    if let MetadataFilterColumn::Uuid { .. } = column {
        let non_null_defined = |key: &str| matches!(normalized.get(key), Some(v) if !v.is_null());
        if non_null_defined("is") || non_null_defined("isNot") {
            return Err(user_input_error(
                "UUID is/isNot comparisons only support null values",
            ));
        }
        // Postgres compares uuids case-insensitively but the in-memory matcher compares raw strings
        for operand in LOWERCASED_SCALAR_OPERANDS {
            if let Some(value) = normalized.get(operand).filter(|v| !v.is_null()).cloned() {
                match value {
                    Value::String(text) => {
                        normalized.insert(operand.to_string(), Value::String(text.to_lowercase()));
                    }
                    _ => {
                        return Err(user_input_error(format!(
                            "value.toLowerCase is not a function ({})",
                            operand
                        )))
                    }
                }
            }
        }
        for operand in ["in", "notIn"] {
            if let Some(values) = normalized.get(operand).filter(|v| !v.is_null()).cloned() {
                let Value::Array(items) = values else {
                    return Err(user_input_error(format!(
                        "values.map is not a function ({})",
                        operand
                    )));
                };
                let mut lowered = Vec::with_capacity(items.len());
                for item in items {
                    match item {
                        Value::String(text) => lowered.push(Value::String(text.to_lowercase())),
                        _ => {
                            return Err(user_input_error(
                                "value.toLowerCase is not a function (list item)",
                            ))
                        }
                    }
                }
                normalized.insert(operand.to_string(), Value::Array(lowered));
            }
        }
        return Ok(normalized);
    }

    Ok(normalized)
}

/// `matchesMetadataComparison({ value, comparison, column })`; `value` is `None` for `undefined`.
fn matches_metadata_comparison(
    value: Option<&Value>,
    comparison: &Map<String, Value>,
    column: &MetadataFilterColumn,
) -> Result<bool, PortError> {
    let normalized_comparison = normalize_metadata_filter_comparison(comparison, column)?;
    let normalized_value: Option<Value> = match (column, value) {
        (MetadataFilterColumn::Uuid { .. }, Some(Value::String(text))) => {
            Some(Value::String(text.to_lowercase()))
        }
        (_, other) => other.cloned(),
    };
    let string_value: Option<&str> = match &normalized_value {
        Some(Value::String(text)) => Some(text.as_str()),
        _ => None,
    };
    // `isDefined(x)`: neither null nor undefined
    let defined =
        |key: &str| -> Option<&Value> { normalized_comparison.get(key).filter(|v| !v.is_null()) };
    // `normalizedValue === comparisonValue`: an undefined value equals nothing in JSON
    let equals = |comparison_value: &Value| match &normalized_value {
        Some(v) => js_strict_equals(v, comparison_value),
        None => false,
    };

    // simpleComparisons, in upstream's order
    if let Some(v) = defined("eq") {
        if !equals(v) {
            return Ok(false);
        }
    }
    if let Some(v) = defined("neq") {
        if equals(v) {
            return Ok(false);
        }
    }
    for (key, accepts) in [
        ("gt", [Ordering::Greater].as_slice()),
        ("gte", [Ordering::Greater, Ordering::Equal].as_slice()),
        ("lt", [Ordering::Less].as_slice()),
        ("lte", [Ordering::Less, Ordering::Equal].as_slice()),
    ] {
        if let Some(comparison_value) = defined(key) {
            let holds = match (string_value, comparison_value.as_str()) {
                (Some(left), Some(right)) => accepts.contains(&js_string_cmp(left, right)),
                _ => false,
            };
            if !holds {
                return Ok(false);
            }
        }
    }

    // like comparisons
    for (key, case_insensitive, negate) in [
        ("like", false, false),
        ("notLike", false, true),
        ("iLike", true, false),
        ("notILike", true, true),
    ] {
        let Some(comparison_value) = defined(key) else {
            continue;
        };
        let (Some(string_value), Some(pattern)) = (string_value, comparison_value.as_str()) else {
            return Ok(false);
        };
        let matches = if case_insensitive {
            matches_sql_like_pattern(&string_value.to_lowercase(), &pattern.to_lowercase())
        } else {
            matches_sql_like_pattern(string_value, pattern)
        };
        if if negate { matches } else { !matches } {
            return Ok(false);
        }
    }

    let includes = |list: &Value| -> Result<bool, PortError> {
        match list {
            Value::Array(items) => Ok(match &normalized_value {
                Some(v) => items.iter().any(|item| js_strict_equals(v, item)),
                None => false,
            }),
            _ => Err(user_input_error(
                "normalizedComparison.in.includes is not a function",
            )),
        }
    };
    if let Some(list) = defined("in") {
        if !includes(list)? {
            return Ok(false);
        }
    }
    if let Some(list) = defined("notIn") {
        if includes(list)? {
            return Ok(false);
        }
    }

    // is / isNot: `!== undefined` (null counts as defined here)
    let value_is_nullish = matches!(&normalized_value, None | Some(Value::Null));
    if let Some(is) = normalized_comparison.get("is") {
        let fails = if is.is_null() {
            !value_is_nullish
        } else {
            !equals(is)
        };
        if fails {
            return Ok(false);
        }
    }
    if let Some(is_not) = normalized_comparison.get("isNot") {
        let fails = if is_not.is_null() {
            value_is_nullish
        } else {
            equals(is_not)
        };
        if fails {
            return Ok(false);
        }
    }

    Ok(true)
}

fn item_matches_filter(
    item: &Value,
    filter: &Map<String, Value>,
    column_by_filter_field: &HashMap<String, MetadataFilterColumn>,
) -> Result<bool, PortError> {
    let sub_filters_of = |filter_value: &Value| -> Result<Vec<Map<String, Value>>, PortError> {
        match filter_value {
            Value::Array(items) => Ok(items
                .iter()
                .map(|v| v.as_object().cloned().unwrap_or_default())
                .collect()),
            _ => Err(user_input_error("filterValue.every is not a function")),
        }
    };
    for (filter_field, filter_value) in object_entries_in_js_order(filter) {
        if filter_value.is_null() {
            continue;
        }

        if filter_field == "and" {
            for sub_filter in sub_filters_of(filter_value)? {
                if !item_matches_filter(item, &sub_filter, column_by_filter_field)? {
                    return Ok(false);
                }
            }
            continue;
        }

        if filter_field == "or" {
            let sub_filters = sub_filters_of(filter_value)?;
            if !sub_filters.is_empty() {
                let mut any = false;
                for sub_filter in &sub_filters {
                    if item_matches_filter(item, sub_filter, column_by_filter_field)? {
                        any = true;
                        break;
                    }
                }
                if !any {
                    return Ok(false);
                }
            }
            continue;
        }

        let Some(column) = column_by_filter_field.get(filter_field.as_str()) else {
            return Err(user_input_error(format!(
                "Unknown filter field: {}",
                filter_field
            )));
        };

        // Reflect.get(item, column.column)
        let value = item.get(column.column());
        let comparison = filter_value.as_object().cloned().unwrap_or_default();
        if !matches_metadata_comparison(value, &comparison, column)? {
            return Ok(false);
        }
    }
    Ok(true)
}

/// `applyMetadataFilterToItems({ items, filter, columnByFilterField })`: the items that match, in order. Errors
/// (`UserInputError`, message only) are raised only when an item is actually evaluated, as upstream: an empty list
/// never throws.
pub fn apply_metadata_filter_to_items(
    items: &[Value],
    filter: &Value,
    column_by_filter_field: &HashMap<String, MetadataFilterColumn>,
) -> Result<Vec<Value>, PortError> {
    let filter = filter.as_object().cloned().unwrap_or_default();
    let mut matching = Vec::new();
    for item in items {
        if item_matches_filter(item, &filter, column_by_filter_field)? {
            matching.push(item.clone());
        }
    }
    Ok(matching)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tail_support::golden;
    use serde_json::json;

    fn columns(pairs: &[(&str, MetadataFilterColumn)]) -> HashMap<String, MetadataFilterColumn> {
        pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.clone()))
            .collect()
    }

    fn uuid(column: &str) -> MetadataFilterColumn {
        MetadataFilterColumn::Uuid {
            column: column.to_string(),
        }
    }

    // ---- apply-metadata-filter-to-items.util.spec.ts (4 cases) -------------------------------------------------

    #[test]
    fn applies_nested_filters_to_batched_in_memory_relations() {
        let items = vec![
            json!({"id": "a", "isActive": true}),
            json!({"id": "b", "isActive": false}),
            json!({"id": "c", "isActive": true}),
        ];
        let result = apply_metadata_filter_to_items(
            &items,
            &json!({"and": [{"isActive": {"is": true}}], "id": {"gt": "a", "lt": "c"}}),
            &columns(&[
                ("id", uuid("id")),
                (
                    "isActive",
                    MetadataFilterColumn::Boolean {
                        column: "isActive".into(),
                        invert_boolean_values: false,
                    },
                ),
            ]),
        )
        .unwrap();
        assert_eq!(result, Vec::<Value>::new());
    }

    #[test]
    fn matches_uuid_filters_regardless_of_operand_casing() {
        let items = vec![json!({"id": "00000000-0000-4000-8000-00000000000a"})];
        let upper = "00000000-0000-4000-8000-00000000000A";
        let cols = columns(&[("id", uuid("id"))]);
        let matching =
            |filter: Value| apply_metadata_filter_to_items(&items, &filter, &cols).unwrap();
        assert_eq!(matching(json!({"id": {"eq": upper}})), items);
        assert_eq!(matching(json!({"id": {"in": [upper]}})), items);
        assert_eq!(matching(json!({"id": {"neq": upper}})), Vec::<Value>::new());
        assert_eq!(
            matching(json!({"id": {"notIn": [upper]}})),
            Vec::<Value>::new()
        );
    }

    #[test]
    fn inverts_aliased_boolean_columns() {
        let items = vec![json!({"id": "a", "isUIEditable": false})];
        let result = apply_metadata_filter_to_items(
            &items,
            &json!({"isUIReadOnly": {"is": true}}),
            &columns(&[(
                "isUIReadOnly",
                MetadataFilterColumn::Boolean {
                    column: "isUIEditable".into(),
                    invert_boolean_values: true,
                },
            )]),
        )
        .unwrap();
        assert_eq!(result, items);
    }

    #[test]
    fn rejects_unknown_filter_fields() {
        let error = apply_metadata_filter_to_items(
            &[json!({"id": "a"})],
            &json!({"unknownField": {"eq": "a"}}),
            &HashMap::new(),
        )
        .unwrap_err();
        assert!(matches!(error, PortError::UserInputError(_)));
        assert_eq!(error.message(), "Unknown filter field: unknownField");
    }

    #[test]
    fn like_matcher_follows_the_regular_expression() {
        assert!(matches_sql_like_pattern("abc", "a%c"));
        assert!(matches_sql_like_pattern("abc", "a_c"));
        // `.` is one UTF-16 unit: an emoji (two units) needs two underscores
        assert!(!matches_sql_like_pattern("\u{1F600}", "_"));
        assert!(matches_sql_like_pattern("\u{1F600}", "__"));
        // `%` does not cross a line terminator
        assert!(!matches_sql_like_pattern("a\nb", "a%b"));
        assert!(!matches_sql_like_pattern("a\u{2028}b", "a_b"));
        assert!(matches_sql_like_pattern("a.c", "a.c"));
        assert!(!matches_sql_like_pattern("abc", "a.c"));
    }

    #[test]
    fn golden_tail_metadata_filter() {
        let rows = golden::rows(include_str!(
            "../../../contract/js-golden/tail-metadata-filter.json"
        ));
        let mut replayed = 0;
        for row in &rows {
            let input = &row["input"];
            let items: Vec<Value> = input["items"]
                .as_array()
                .unwrap()
                .iter()
                .map(golden::strip_undefined)
                .collect();
            let filter = golden::strip_undefined(&input["filter"]);
            let cols: HashMap<String, MetadataFilterColumn> = input["columnByFilterField"]
                .as_object()
                .unwrap()
                .iter()
                .map(|(k, v)| (k.clone(), MetadataFilterColumn::from_json(v).unwrap()))
                .collect();
            let got = apply_metadata_filter_to_items(&items, &filter, &cols);
            match (got, row.get("throws")) {
                (Ok(matching), None) => assert_eq!(
                    Value::Array(matching).to_string(),
                    golden::strip_undefined(&row["output"]).to_string(),
                    "row {}",
                    row
                ),
                (Err(error), Some(throws)) => {
                    assert_eq!(
                        error.message(),
                        throws["message"].as_str().unwrap(),
                        "row {}",
                        row
                    );
                    assert!(matches!(error, PortError::UserInputError(_)));
                }
                (other, _) => panic!("row {} -> {:?}", row, other),
            }
            replayed += 1;
        }
        assert_eq!(replayed, rows.len());
        assert_eq!(rows.len(), 1487);
    }
}
