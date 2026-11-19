//! Q-014 `filter_helpers`: emptiness, array-value assertion and key
//! resolution for record filters.
//!
//! Ports, file by file:
//!
//! - `packages/twenty-server/src/engine/api/common/common-query-runners/utils/is-record-filter-empty.util.ts`
//!   -> [`is_record_filter_empty`]
//! - `packages/twenty-server/src/engine/record-filter/utils/assert-array-operator-value-is-non-empty-array-or-throw.util.ts`
//!   -> [`assert_array_operator_value_is_non_empty_array_or_throw`]
//! - `packages/twenty-server/src/engine/record-filter/utils/resolve-filter-key-field-metadata.util.ts`
//!   -> [`resolve_filter_key_field_metadata`]
//!
//! `resolveFilterKeyFieldMetadata` works on upstream's
//! `FlatEntityMaps<FlatFieldMetadata>` (an id ->
//! universalIdentifier -> entity double map via
//! `find-flat-entity-by-id-in-flat-entity-maps.util.ts`): per the queue
//! note it takes plain maps here — name -> id, join column -> id and
//! id -> field — and the caller adapts.

use crate::port_errors::{RecordFilterException, RecordFilterExceptionCode};
use serde_json::Value;
use std::collections::HashMap;

/// `isRecordFilterEmpty`: a filter is empty when it has no keys, or only
/// and/or groups (or a `not`) that are themselves empty. `and`/`or` with a
/// null value count as empty (upstream maps undefined to `[]`); a defined
/// but non-array group value would crash upstream and counts as non-empty
/// here.
pub fn is_record_filter_empty(filter: &Value) -> bool {
    let Some(entries) = filter.as_object() else {
        return false;
    };

    if entries.is_empty() {
        return true;
    }

    entries
        .iter()
        .all(|(filter_key, filter_value)| match filter_key.as_str() {
            "and" | "or" => match filter_value {
                Value::Null => true,
                Value::Array(sub_filters) => sub_filters.iter().all(is_record_filter_empty),
                _ => false,
            },
            "not" => match filter_value {
                Value::Null => true,
                negated_filter => is_record_filter_empty(negated_filter),
            },
            _ => false,
        })
}

const ARRAY_OPERATORS: [&str; 3] = ["in", "contains", "notContains"];

/// `assertArrayOperatorValueIsNonEmptyArrayOrThrow`.
pub fn assert_array_operator_value_is_non_empty_array_or_throw(
    operator: &str,
    value: Option<&Value>,
    key: &str,
) -> Result<(), RecordFilterException> {
    if ARRAY_OPERATORS.contains(&operator)
        && !matches!(value, Some(Value::Array(items)) if !items.is_empty())
    {
        return Err(RecordFilterException::new(
            format!("Invalid filter value for field {key}. Expected non-empty array"),
            RecordFilterExceptionCode::InvalidQueryInput,
            "Invalid filter value",
        ));
    }

    Ok(())
}

/// The outcome of [`resolve_filter_key_field_metadata`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedFilterKeyFieldMetadata<'a, T> {
    pub field_metadata: Option<&'a T>,
    /// The filter key matched a field NAME (rather than a join column).
    pub is_referenced_by_field_name: bool,
}

/// `resolveFilterKeyFieldMetadata`: a filter key resolves by field name
/// first, else by join column name; the two id maps collapse upstream's
/// universalIdentifier indirection (`findFlatEntityByIdInFlatEntityMaps`
/// returns undefined for an id no entity has).
pub fn resolve_filter_key_field_metadata<'a, T>(
    filter_key: &str,
    field_id_by_name: &HashMap<String, String>,
    field_id_by_join_column_name: &HashMap<String, String>,
    field_by_id: &'a HashMap<String, T>,
) -> ResolvedFilterKeyFieldMetadata<'a, T> {
    let is_referenced_by_field_name = field_id_by_name.contains_key(filter_key);

    let field_metadata_id = field_id_by_name
        .get(filter_key)
        .or_else(|| field_id_by_join_column_name.get(filter_key));

    let field_metadata = field_metadata_id.and_then(|id| field_by_id.get(id));

    ResolvedFilterKeyFieldMetadata {
        field_metadata,
        is_referenced_by_field_name,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    // is-record-filter-empty.util.spec.ts: all 9 cases.
    #[test]
    fn spec_filter_with_no_keys_is_empty() {
        assert!(is_record_filter_empty(&json!({})));
    }

    #[test]
    fn spec_empty_and_group_is_empty() {
        assert!(is_record_filter_empty(&json!({"and": []})));
    }

    #[test]
    fn spec_empty_or_group_is_empty() {
        assert!(is_record_filter_empty(&json!({"or": []})));
    }

    #[test]
    fn spec_not_wrapping_empty_is_empty() {
        assert!(is_record_filter_empty(&json!({"not": {}})));
    }

    #[test]
    fn spec_group_of_empty_elements_is_empty() {
        assert!(is_record_filter_empty(&json!({"and": [{}, {"or": []}]})));
    }

    #[test]
    fn spec_id_condition_is_not_empty() {
        assert!(!is_record_filter_empty(&json!({
            "id": {"in": ["20202020-0000-0000-0000-000000000000"]}
        })));
    }

    #[test]
    fn spec_field_condition_is_not_empty() {
        assert!(!is_record_filter_empty(&json!({"name": {"eq": "Twenty"}})));
    }

    #[test]
    fn spec_group_with_real_condition_is_not_empty() {
        assert!(!is_record_filter_empty(
            &json!({"and": [{}, {"name": {"eq": "Twenty"}}]})
        ));
    }

    #[test]
    fn spec_not_wrapping_real_condition_is_not_empty() {
        assert!(!is_record_filter_empty(
            &json!({"not": {"name": {"eq": "Twenty"}}})
        ));
    }

    // The other two functions have no spec of their own.
    #[test]
    fn array_operator_assertion() {
        // Non-array operators never throw.
        assert!(assert_array_operator_value_is_non_empty_array_or_throw(
            "eq",
            Some(&json!("x")),
            "field"
        )
        .is_ok());
        // Array operators need a non-empty array.
        for operator in ["in", "contains", "notContains"] {
            assert!(
                assert_array_operator_value_is_non_empty_array_or_throw(
                    operator,
                    Some(&json!(["a"])),
                    "field"
                )
                .is_ok(),
                "operator {operator}"
            );
            let error = assert_array_operator_value_is_non_empty_array_or_throw(
                operator,
                Some(&json!([])),
                "field",
            )
            .unwrap_err();
            assert_eq!(
                error.message(),
                "Invalid filter value for field field. Expected non-empty array"
            );
            assert_eq!(error.code(), &RecordFilterExceptionCode::InvalidQueryInput);
            assert_eq!(error.user_friendly_message(), "Invalid filter value");
            assert!(assert_array_operator_value_is_non_empty_array_or_throw(
                operator,
                Some(&json!("nope")),
                "field"
            )
            .is_err());
            assert!(assert_array_operator_value_is_non_empty_array_or_throw(
                operator, None, "field"
            )
            .is_err());
        }
    }

    #[test]
    fn filter_key_resolves_by_name_then_join_column() {
        #[derive(Debug, Clone, PartialEq)]
        struct Field(&'static str);

        let field_by_id: HashMap<String, Field> = HashMap::from([
            ("f1".to_string(), Field("byName")),
            ("f2".to_string(), Field("byJoinColumn")),
        ]);
        let field_id_by_name = HashMap::from([("name".to_string(), "f1".to_string())]);
        let field_id_by_join_column_name =
            HashMap::from([("companyId".to_string(), "f2".to_string())]);

        let resolved = resolve_filter_key_field_metadata(
            "name",
            &field_id_by_name,
            &field_id_by_join_column_name,
            &field_by_id,
        );
        assert_eq!(
            resolved,
            ResolvedFilterKeyFieldMetadata {
                field_metadata: Some(&Field("byName")),
                is_referenced_by_field_name: true,
            }
        );

        let resolved = resolve_filter_key_field_metadata(
            "companyId",
            &field_id_by_name,
            &field_id_by_join_column_name,
            &field_by_id,
        );
        assert_eq!(
            resolved,
            ResolvedFilterKeyFieldMetadata {
                field_metadata: Some(&Field("byJoinColumn")),
                is_referenced_by_field_name: false,
            }
        );

        // An unknown key resolves to nothing, by neither route.
        let resolved = resolve_filter_key_field_metadata(
            "nope",
            &field_id_by_name,
            &field_id_by_join_column_name,
            &field_by_id,
        );
        assert_eq!(
            resolved,
            ResolvedFilterKeyFieldMetadata {
                field_metadata: None,
                is_referenced_by_field_name: false,
            }
        );

        // A name match wins over a join-column match for the same key, and
        // an id no entity has resolves to nothing.
        let both = HashMap::from([("both".to_string(), "f1".to_string())]);
        let resolved = resolve_filter_key_field_metadata("both", &both, &both, &field_by_id);
        assert!(resolved.is_referenced_by_field_name);
        let dangling_name = HashMap::from([("gone".to_string(), "nope".to_string())]);
        let resolved = resolve_filter_key_field_metadata(
            "gone",
            &dangling_name,
            &HashMap::new(),
            &field_by_id,
        );
        assert_eq!(resolved.field_metadata, None);
    }
}
