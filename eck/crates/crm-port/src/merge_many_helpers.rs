//! Q-033 `merge_many_helpers`: support for merging records.
//!
//! Ports, all under `packages/twenty-server/src/engine/api/common/common-query-runners/utils/`:
//! `compute-duplicate-keys.util.ts` -> [`compute_duplicate_keys`],
//! `compute-duplicate-key-column-groups-for-join-column.util.ts` ->
//! [`compute_duplicate_key_column_groups_for_join_column`],
//! `split-related-record-ids-to-migrate-and-soft-delete.util.ts` ->
//! [`split_related_record_ids_to_migrate_and_soft_delete`], `find-record-keys-changed-by-merge.util.ts` ->
//! [`find_record_keys_changed_by_merge`] (with `normalizeEmptyValues`).
//!
//! Values are [`MergeValue`] (Q-030); metadata is the Q-032 view (`get_conflicting_fields` of
//! [`crate::upsert_matching`]).
//!
//! The duplicate key is `JSON.stringify([columns, values])`: [`crate::upsert_matching::json_stringify`] writes it
//! (numbers as JS prints them, `NaN` / `Infinity` as `null`, a Date as its ISO text).
//!
//! `isEqual` of `lodash.isequal` is [`is_equal`]: values here are the output of `normalizeEmptyValues`, so only
//! null, booleans, numbers (`0` equals `-0`, `1` equals `1.0`: compared as `f64`), strings, arrays and plain
//! objects (same keys, order does not matter) occur; two function values are never the same reference.
//!
//! FINDING (pinned by rows): `normalizeEmptyValues` takes a Date for a plain object (`isPlainObject` is `typeof
//! value === 'object' && value !== null && !Array.isArray(value)`, `twenty-shared/src/utils/typeguard/
//! isPlainObject.ts`), and `Object.fromEntries(Object.entries(date))` is `{}`: any two VALID dates normalise to
//! `{}` and compare equal, so `findRecordKeysChangedByMerge` does not report a date that differs from the priority
//! record's date, only one the priority record lacks (the spec case).
//!
//! Not covered: record keys that name `Object.prototype` members (`recordKey in mergedData` is true for them in
//! JS), the same function reference on both sides of `findRecordKeysChangedByMerge`.

use crate::merge_field_values::{has_record_field_value, MergeValue};
use crate::port_metadata::{PortFieldMetadata, PortIndexMetadata, PortObjectMetadata};
use crate::upsert_matching::{get_conflicting_fields, json_stringify};
use std::collections::HashMap;

/// `computeDuplicateKeys`: for each group of columns whose values are all defined, the key
/// `JSON.stringify([columns, values])`.
pub fn compute_duplicate_keys(
    record: &MergeValue,
    duplicate_key_column_groups: &[Vec<String>],
) -> Vec<String> {
    duplicate_key_column_groups
        .iter()
        .filter_map(|columns| {
            let values: Vec<&MergeValue> = columns
                .iter()
                .map(|column| record.optional_property(column))
                .collect();
            if !values.iter().all(|value| value.is_defined()) {
                return None;
            }
            Some(format!(
                "[[{}],[{}]]",
                columns
                    .iter()
                    .map(|column| serde_json::to_string(column).unwrap_or_default())
                    .collect::<Vec<_>>()
                    .join(","),
                values
                    .iter()
                    .map(|value| json_stringify(value).unwrap_or_else(|| "null".to_string()))
                    .collect::<Vec<_>>()
                    .join(",")
            ))
        })
        .collect()
}

/// `computeDuplicateKeyColumnGroupsForJoinColumn`: the unique-index column groups that contain the join column,
/// each without it.
pub fn compute_duplicate_key_column_groups_for_join_column(
    flat_object_metadata: &PortObjectMetadata,
    index_metadata_ids: &[String],
    fields_by_id: &HashMap<String, PortFieldMetadata>,
    indexes_by_id: &HashMap<String, PortIndexMetadata>,
    join_column_name: &str,
) -> Vec<Vec<String>> {
    get_conflicting_fields(
        flat_object_metadata,
        index_metadata_ids,
        fields_by_id,
        indexes_by_id,
    )
    .into_iter()
    .map(|group| {
        group
            .conflicting_properties
            .into_iter()
            .map(|property| property.column)
            .collect::<Vec<_>>()
    })
    .filter(|columns| columns.iter().any(|column| column == join_column_name))
    .map(|columns| {
        columns
            .into_iter()
            .filter(|column| column != join_column_name)
            .collect()
    })
    .collect()
}

/// The result of [`split_related_record_ids_to_migrate_and_soft_delete`]; the ids are the records' `id` values
/// as they are (`undefined` when a record has none).
#[derive(Debug, Clone, PartialEq)]
pub struct MigrateAndSoftDelete {
    pub ids_to_migrate: Vec<MergeValue>,
    pub ids_to_soft_delete: Vec<MergeValue>,
}

/// `splitRelatedRecordIdsToMigrateAndSoftDelete`: a record of the deleted records whose duplicate key is already
/// taken (by the priority record's records, or by an earlier migrated one) is soft deleted, the others migrate
/// and take their keys.
pub fn split_related_record_ids_to_migrate_and_soft_delete(
    related_records_of_records_to_delete: &[MergeValue],
    related_records_of_priority_record: &[MergeValue],
    duplicate_key_column_groups: &[Vec<String>],
) -> MigrateAndSoftDelete {
    let mut taken_duplicate_keys: Vec<String> = Vec::new();
    for record in related_records_of_priority_record {
        for key in compute_duplicate_keys(record, duplicate_key_column_groups) {
            if !taken_duplicate_keys.contains(&key) {
                taken_duplicate_keys.push(key);
            }
        }
    }

    let mut ids_to_migrate = Vec::new();
    let mut ids_to_soft_delete = Vec::new();
    for record in related_records_of_records_to_delete {
        let duplicate_keys = compute_duplicate_keys(record, duplicate_key_column_groups);
        let id = record.optional_property("id").clone();
        if duplicate_keys
            .iter()
            .any(|key| taken_duplicate_keys.contains(key))
        {
            ids_to_soft_delete.push(id);
            continue;
        }
        for key in duplicate_keys {
            if !taken_duplicate_keys.contains(&key) {
                taken_duplicate_keys.push(key);
            }
        }
        ids_to_migrate.push(id);
    }
    MigrateAndSoftDelete {
        ids_to_migrate,
        ids_to_soft_delete,
    }
}

/// `normalizeEmptyValues`: `null` for what `hasRecordFieldValue` rejects, arrays and plain objects normalised
/// item by item (a valid Date is a plain object with no own keys, see the module doc).
fn normalize_empty_values(value: &MergeValue) -> MergeValue {
    if !has_record_field_value(value) {
        return MergeValue::Null;
    }
    match value {
        MergeValue::Array(items) => {
            MergeValue::Array(items.iter().map(normalize_empty_values).collect())
        }
        MergeValue::Object(entries) => MergeValue::Object(
            entries
                .iter()
                .map(|(key, item)| (key.clone(), normalize_empty_values(item)))
                .collect(),
        ),
        MergeValue::Date(_) => MergeValue::Object(Vec::new()),
        other => other.clone(),
    }
}

/// `isEqual` (`lodash.isequal`) for normalised values.
fn is_equal(a: &MergeValue, b: &MergeValue) -> bool {
    match (a, b) {
        (MergeValue::Undefined, MergeValue::Undefined) | (MergeValue::Null, MergeValue::Null) => {
            true
        }
        (MergeValue::Bool(x), MergeValue::Bool(y)) => x == y,
        (MergeValue::Number(x), MergeValue::Number(y)) => x == y || (x.is_nan() && y.is_nan()),
        (MergeValue::String(x), MergeValue::String(y)) => x == y,
        (MergeValue::Array(x), MergeValue::Array(y)) => {
            x.len() == y.len() && x.iter().zip(y).all(|(p, q)| is_equal(p, q))
        }
        (MergeValue::Object(x), MergeValue::Object(y)) => {
            x.len() == y.len()
                && x.iter().all(|(key, value)| {
                    y.iter()
                        .find(|(other_key, _)| other_key == key)
                        .is_some_and(|(_, other)| is_equal(value, other))
                })
        }
        // two functions are equal only as the same reference, which a value cannot be
        _ => false,
    }
}

/// `findRecordKeysChangedByMerge`: the record keys that the merged data holds (`key in mergedData`, an own key
/// with an `undefined` value counts) whose normalised value differs from the priority record's.
pub fn find_record_keys_changed_by_merge(
    merged_data: &MergeValue,
    priority_record: &MergeValue,
    record_keys: &[String],
) -> Vec<String> {
    let has_key = |key: &str| match merged_data {
        MergeValue::Object(entries) => entries.iter().any(|(name, _)| name == key),
        _ => false,
    };
    record_keys
        .iter()
        .filter(|record_key| {
            has_key(record_key)
                && !is_equal(
                    &normalize_empty_values(merged_data.optional_property(record_key)),
                    &normalize_empty_values(priority_record.optional_property(record_key)),
                )
        })
        .cloned()
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::port_metadata::{PortFieldSettings, PortIndexFieldMetadata, RelationType};
    use crm_core::metadata::FieldType;
    use serde_json::{json, Value};

    fn mv(value: Value) -> MergeValue {
        MergeValue::from(&value)
    }

    fn groups(value: Value) -> Vec<Vec<String>> {
        value
            .as_array()
            .unwrap()
            .iter()
            .map(|group| {
                group
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|c| c.as_str().unwrap().to_string())
                    .collect()
            })
            .collect()
    }

    // ---- compute-duplicate-keys.util.spec.ts: 6 `it` / 6 `expect` -------------------------------------------------

    fn spec_record() -> MergeValue {
        mv(
            json!({"id": "recordId", "messageThreadId": "thread-1", "role": "FROM", "externalId": null}),
        )
    }

    #[test]
    fn should_return_no_key_when_the_related_object_has_no_duplicate_key_column_group() {
        assert!(compute_duplicate_keys(&spec_record(), &[]).is_empty());
    }

    #[test]
    fn should_return_one_key_per_duplicate_key_column_group() {
        let keys = compute_duplicate_keys(
            &spec_record(),
            &groups(json!([["messageThreadId"], ["role"]])),
        );
        assert_eq!(keys.len(), 2);
    }

    #[test]
    fn should_give_the_same_key_to_two_records_sharing_every_column_of_a_group() {
        let g = groups(json!([["messageThreadId", "role"]]));
        let other =
            mv(json!({"id": "otherRecordId", "messageThreadId": "thread-1", "role": "FROM"}));
        assert_eq!(
            compute_duplicate_keys(&spec_record(), &g),
            compute_duplicate_keys(&other, &g)
        );
    }

    #[test]
    fn should_give_different_keys_to_groups_made_of_different_columns_holding_the_same_value() {
        let record = mv(json!({"id": "recordId", "firstColumn": "value", "secondColumn": "value"}));
        let keys =
            compute_duplicate_keys(&record, &groups(json!([["firstColumn"], ["secondColumn"]])));
        assert_ne!(keys[0], keys[1]);
    }

    #[test]
    fn should_skip_a_group_holding_a_null_since_postgres_lets_those_rows_coexist() {
        let with_null = compute_duplicate_keys(
            &spec_record(),
            &groups(json!([["messageThreadId"], ["externalId"]])),
        );
        let without = compute_duplicate_keys(&spec_record(), &groups(json!([["messageThreadId"]])));
        assert_eq!(with_null, without);
    }

    #[test]
    fn should_return_a_single_shared_key_when_a_group_has_no_column_so_one_record_may_hold_it() {
        let other = mv(json!({"id": "otherRecordId"}));
        let g = groups(json!([[]]));
        assert_eq!(
            compute_duplicate_keys(&spec_record(), &g),
            compute_duplicate_keys(&other, &g)
        );
    }

    // ---- compute-duplicate-key-column-groups-for-join-column.util.spec.ts: 4 `it` / 4 `expect` --------------------

    fn field(id: &str, name: &str, field_type: FieldType) -> PortFieldMetadata {
        PortFieldMetadata {
            id: id.to_string(),
            universal_identifier: id.to_string(),
            name: name.to_string(),
            object_metadata_id: "messageThreadTargetObjectId".to_string(),
            field_type: field_type.clone(),
            is_nullable: false,
            relation_target_object_metadata_id: None,
            morph_id: None,
            settings: PortFieldSettings {
                relation_type: (field_type == FieldType::Relation)
                    .then_some(RelationType::ManyToOne),
            },
        }
    }

    fn index(id: &str, is_unique: bool, field_ids: &[&str]) -> PortIndexMetadata {
        PortIndexMetadata {
            id: id.to_string(),
            is_unique,
            index_where_clause: None,
            flat_index_field_metadatas: field_ids
                .iter()
                .enumerate()
                .map(|(order, field_id)| PortIndexFieldMetadata {
                    field_metadata_id: field_id.to_string(),
                    sub_field_name: None,
                    order: order as f64,
                })
                .collect(),
        }
    }

    fn compute_groups(indexes: Vec<PortIndexMetadata>, join_column_name: &str) -> Vec<Vec<String>> {
        let fields = [
            field("idFieldId", "id", FieldType::Uuid),
            field("messageThreadFieldId", "messageThread", FieldType::Relation),
            field("targetPersonFieldId", "targetPerson", FieldType::Relation),
        ];
        let object = PortObjectMetadata {
            id: "messageThreadTargetObjectId".to_string(),
            name_singular: "messageThreadTarget".to_string(),
            field_ids: fields.iter().map(|f| f.id.clone()).collect(),
        };
        let index_ids: Vec<String> = indexes.iter().map(|i| i.id.clone()).collect();
        let fields_by_id = fields.into_iter().map(|f| (f.id.clone(), f)).collect();
        let indexes_by_id = indexes.into_iter().map(|i| (i.id.clone(), i)).collect();
        compute_duplicate_key_column_groups_for_join_column(
            &object,
            &index_ids,
            &fields_by_id,
            &indexes_by_id,
            join_column_name,
        )
    }

    fn composite_unique_index() -> PortIndexMetadata {
        index(
            "messageThreadTargetPersonUniqueIndex",
            true,
            &["messageThreadFieldId", "targetPersonFieldId"],
        )
    }

    #[test]
    fn should_return_the_sibling_columns_of_a_unique_index_covering_the_join_column() {
        assert_eq!(
            compute_groups(vec![composite_unique_index()], "targetPersonId"),
            groups(json!([["messageThreadId"]]))
        );
    }

    #[test]
    fn should_return_nothing_for_a_join_column_no_unique_index_covers() {
        assert!(compute_groups(vec![composite_unique_index()], "targetCompanyId").is_empty());
    }

    #[test]
    fn should_ignore_indexes_that_are_not_unique() {
        let non_unique = index(
            "messageThreadIdIndex",
            false,
            &["messageThreadFieldId", "targetPersonFieldId"],
        );
        assert!(compute_groups(vec![non_unique], "targetPersonId").is_empty());
    }

    #[test]
    fn should_return_an_empty_group_when_the_join_column_alone_must_stay_unique() {
        let alone = index("targetPersonUniqueIndex", true, &["targetPersonFieldId"]);
        assert_eq!(
            compute_groups(vec![alone], "targetPersonId"),
            vec![Vec::<String>::new()]
        );
    }

    // ---- split-related-record-ids-to-migrate-and-soft-delete.util.spec.ts: 7 `it` / 7 `expect` -------------------

    fn related(id: &str, columns: Value) -> MergeValue {
        let mut entries = vec![("id".to_string(), MergeValue::String(id.to_string()))];
        if let MergeValue::Object(more) = mv(columns) {
            entries.extend(more);
        }
        MergeValue::Object(entries)
    }

    fn ids(values: &[MergeValue]) -> Vec<String> {
        values
            .iter()
            .map(|value| match value {
                MergeValue::String(text) => text.clone(),
                other => panic!("not a string: {other:?}"),
            })
            .collect()
    }

    fn strings(values: &[&str]) -> Vec<String> {
        values.iter().map(|v| v.to_string()).collect()
    }

    #[test]
    fn should_migrate_every_record_when_the_related_object_has_no_conflicting_column_group() {
        let result = split_related_record_ids_to_migrate_and_soft_delete(
            &[related("first", json!({})), related("second", json!({}))],
            &[related("third", json!({}))],
            &[],
        );
        assert_eq!(ids(&result.ids_to_migrate), strings(&["first", "second"]));
        assert!(result.ids_to_soft_delete.is_empty());
    }

    #[test]
    fn should_soft_delete_a_record_the_priority_record_already_holds_an_equivalent_of() {
        let result = split_related_record_ids_to_migrate_and_soft_delete(
            &[
                related("shared", json!({"messageThreadId": "thread-1"})),
                related("exclusive", json!({"messageThreadId": "thread-2"})),
            ],
            &[related("priority", json!({"messageThreadId": "thread-1"}))],
            &groups(json!([["messageThreadId"]])),
        );
        assert_eq!(ids(&result.ids_to_migrate), strings(&["exclusive"]));
        assert_eq!(ids(&result.ids_to_soft_delete), strings(&["shared"]));
    }

    #[test]
    fn should_keep_a_single_record_when_several_records_to_migrate_collide_with_each_other() {
        let result = split_related_record_ids_to_migrate_and_soft_delete(
            &[
                related("first", json!({"messageThreadId": "thread-1"})),
                related("second", json!({"messageThreadId": "thread-1"})),
                related("third", json!({"messageThreadId": "thread-1"})),
            ],
            &[],
            &groups(json!([["messageThreadId"]])),
        );
        assert_eq!(ids(&result.ids_to_migrate), strings(&["first"]));
        assert_eq!(
            ids(&result.ids_to_soft_delete),
            strings(&["second", "third"])
        );
    }

    #[test]
    fn should_migrate_records_whose_conflicting_column_is_null_since_postgres_lets_those_coexist() {
        let result = split_related_record_ids_to_migrate_and_soft_delete(
            &[
                related("first", json!({"messageThreadId": null})),
                related("second", json!({"messageThreadId": null})),
            ],
            &[related("priority", json!({"messageThreadId": null}))],
            &groups(json!([["messageThreadId"]])),
        );
        assert_eq!(ids(&result.ids_to_migrate), strings(&["first", "second"]));
        assert!(result.ids_to_soft_delete.is_empty());
    }

    #[test]
    fn should_only_collide_when_every_column_of_a_group_matches() {
        let result = split_related_record_ids_to_migrate_and_soft_delete(
            &[
                related("same-pair", json!({"threadId": "a", "role": "FROM"})),
                related(
                    "same-thread-other-role",
                    json!({"threadId": "a", "role": "TO"}),
                ),
            ],
            &[related(
                "priority",
                json!({"threadId": "a", "role": "FROM"}),
            )],
            &groups(json!([["threadId", "role"]])),
        );
        assert_eq!(
            ids(&result.ids_to_migrate),
            strings(&["same-thread-other-role"])
        );
        assert_eq!(ids(&result.ids_to_soft_delete), strings(&["same-pair"]));
    }

    #[test]
    fn should_keep_at_most_one_record_when_the_join_column_alone_must_stay_unique() {
        let result = split_related_record_ids_to_migrate_and_soft_delete(
            &[related("first", json!({})), related("second", json!({}))],
            &[related("priority", json!({}))],
            &groups(json!([[]])),
        );
        assert!(result.ids_to_migrate.is_empty());
        assert_eq!(
            ids(&result.ids_to_soft_delete),
            strings(&["first", "second"])
        );
    }

    #[test]
    fn should_soft_delete_a_record_colliding_on_any_one_of_several_conflicting_column_groups() {
        let result = split_related_record_ids_to_migrate_and_soft_delete(
            &[related(
                "collides-on-second-group",
                json!({"threadId": "b", "externalId": "x"}),
            )],
            &[related(
                "priority",
                json!({"threadId": "a", "externalId": "x"}),
            )],
            &groups(json!([["threadId"], ["externalId"]])),
        );
        assert!(result.ids_to_migrate.is_empty());
        assert_eq!(
            ids(&result.ids_to_soft_delete),
            strings(&["collides-on-second-group"])
        );
    }

    // ---- find-record-keys-changed-by-merge.util.spec.ts: 5 `it` / 5 `expect` --------------------------------------

    fn changed(merged: MergeValue, priority: MergeValue, keys: &[&str]) -> Vec<String> {
        find_record_keys_changed_by_merge(&merged, &priority, &strings(keys))
    }

    #[test]
    fn should_return_the_keys_whose_merged_value_differs_from_the_priority_record() {
        let result = changed(
            mv(json!({"salary": 120000, "jobTitle": "CEO"})),
            mv(json!({"id": "priority", "salary": null, "jobTitle": "CEO"})),
            &["salary", "jobTitle"],
        );
        assert_eq!(result, strings(&["salary"]));
    }

    #[test]
    fn should_compare_composite_values_deeply() {
        let result = changed(
            mv(json!({
                "emails": {"primaryEmail": "a@acme.com", "additionalEmails": ["b@acme.com"]},
                "phones": {"primaryPhoneNumber": "123", "additionalPhones": null}
            })),
            mv(json!({
                "id": "priority",
                "emails": {"primaryEmail": "a@acme.com", "additionalEmails": null},
                "phones": {"primaryPhoneNumber": "123", "additionalPhones": null}
            })),
            &["emails", "phones"],
        );
        assert_eq!(result, strings(&["emails"]));
    }

    #[test]
    fn should_treat_empty_arrays_and_null_sub_fields_as_the_same_value() {
        let result = changed(
            mv(json!({"phones": {
                "primaryPhoneNumber": "123456789",
                "primaryPhoneCountryCode": "FR",
                "primaryPhoneCallingCode": "+33",
                "additionalPhones": null
            }})),
            mv(json!({"id": "priority", "phones": {
                "primaryPhoneNumber": "123456789",
                "primaryPhoneCountryCode": "FR",
                "primaryPhoneCallingCode": "+33",
                "additionalPhones": []
            }})),
            &["phones"],
        );
        assert!(result.is_empty());
    }

    #[test]
    fn should_detect_a_date_the_priority_record_does_not_hold() {
        let merged = MergeValue::Object(vec![(
            "birthday".into(),
            MergeValue::Date(Some("2026-01-15T10:00:00.000Z".into())),
        )]);
        let result = changed(
            merged,
            mv(json!({"id": "priority", "birthday": null})),
            &["birthday"],
        );
        assert_eq!(result, strings(&["birthday"]));
    }

    #[test]
    fn should_ignore_keys_the_merge_leaves_untouched() {
        let result = changed(
            mv(json!({})),
            mv(json!({"id": "priority", "salary": 120000})),
            &["salary"],
        );
        assert!(result.is_empty());
    }

    // ---- own -------------------------------------------------------------------------------------------------------

    #[test]
    fn two_valid_dates_normalise_alike_so_a_different_date_is_not_reported() {
        let date =
            |iso: &str| MergeValue::Object(vec![("d".into(), MergeValue::Date(Some(iso.into())))]);
        let result = changed(
            date("2026-01-15T10:00:00.000Z"),
            date("2000-01-01T00:00:00.000Z"),
            &["d"],
        );
        assert!(result.is_empty());
    }

    #[test]
    fn short_inputs_do_not_panic() {
        assert!(compute_duplicate_keys(&MergeValue::Object(vec![]), &[]).is_empty());
        let result = split_related_record_ids_to_migrate_and_soft_delete(&[], &[], &[]);
        assert!(result.ids_to_migrate.is_empty() && result.ids_to_soft_delete.is_empty());
        assert!(changed(MergeValue::Object(vec![]), MergeValue::Object(vec![]), &[]).is_empty());
        assert!(compute_groups(vec![], "x").is_empty());
        assert_eq!(
            compute_duplicate_keys(&MergeValue::Object(vec![]), &groups(json!([[]]))),
            vec!["[[],[]]".to_string()]
        );
    }

    /// The golden test: every row of merge-many-helpers.json.
    #[test]
    fn golden_merge_many_helpers() {
        use crate::golden::{self, Outcome};

        let golden = golden::load(include_str!(
            "../../../contract/js-golden/merge-many-helpers.json"
        ));
        let one = MergeValue::from_tagged;
        let many = |value: &Value| -> Vec<MergeValue> {
            match MergeValue::from_tagged(value) {
                MergeValue::Array(items) => items,
                other => panic!("not an array: {other:?}"),
            }
        };
        let column_groups = |value: &Value| -> Vec<Vec<String>> {
            value
                .as_array()
                .into_iter()
                .flatten()
                .map(|group| {
                    group
                        .as_array()
                        .into_iter()
                        .flatten()
                        .map(|c| c.as_str().unwrap_or_default().to_string())
                        .collect()
                })
                .collect()
        };
        let stats = golden::replay("merge-many-helpers", &golden, |row| {
            let input = &row.input;
            let output = match row.function.as_deref().unwrap_or_default() {
                "computeDuplicateKeys" => json!(compute_duplicate_keys(
                    &one(&input["record"]),
                    &column_groups(&input["duplicateKeyColumnGroups"])
                )),
                "computeDuplicateKeyColumnGroupsForJoinColumn" => {
                    let mut fields_by_id = HashMap::new();
                    for f in input["fields"].as_array().into_iter().flatten() {
                        if f.get("notInMaps").and_then(Value::as_bool) == Some(true) {
                            continue;
                        }
                        let id = f["id"].as_str().unwrap_or_default().to_string();
                        let mut port = field(
                            &id,
                            f["name"].as_str().unwrap_or_default(),
                            FieldType::from_upstream(f["type"].as_str().unwrap_or_default()),
                        );
                        port.universal_identifier = f
                            .get("universalIdentifier")
                            .and_then(Value::as_str)
                            .unwrap_or(&id)
                            .to_string();
                        port.morph_id = f.get("morphId").and_then(Value::as_str).map(String::from);
                        port.settings.relation_type = f
                            .get("settings")
                            .and_then(|settings| settings.get("relationType"))
                            .and_then(Value::as_str)
                            .and_then(RelationType::from_code);
                        fields_by_id.insert(id, port);
                    }
                    let mut indexes_by_id = HashMap::new();
                    for ix in input["indexes"].as_array().into_iter().flatten() {
                        let id = ix["id"].as_str().unwrap_or_default().to_string();
                        indexes_by_id.insert(
                            id.clone(),
                            PortIndexMetadata {
                                id,
                                is_unique: ix["isUnique"].as_bool().unwrap_or(false),
                                index_where_clause: ix["indexWhereClause"]
                                    .as_str()
                                    .map(String::from),
                                flat_index_field_metadatas: ix["fields"]
                                    .as_array()
                                    .into_iter()
                                    .flatten()
                                    .map(|f| PortIndexFieldMetadata {
                                        field_metadata_id: f["fieldMetadataId"]
                                            .as_str()
                                            .unwrap_or_default()
                                            .to_string(),
                                        sub_field_name: f["subFieldName"]
                                            .as_str()
                                            .map(String::from),
                                        order: f["order"].as_f64().unwrap_or(f64::NAN),
                                    })
                                    .collect(),
                            },
                        );
                    }
                    let strs = |value: &Value| -> Vec<String> {
                        value
                            .as_array()
                            .into_iter()
                            .flatten()
                            .map(|id| id.as_str().unwrap_or_default().to_string())
                            .collect()
                    };
                    let object = PortObjectMetadata {
                        id: "o".to_string(),
                        name_singular: String::new(),
                        field_ids: strs(&input["object"]["fieldIds"]),
                    };
                    json!(compute_duplicate_key_column_groups_for_join_column(
                        &object,
                        &strs(&input["object"]["indexMetadataIds"]),
                        &fields_by_id,
                        &indexes_by_id,
                        input["joinColumnName"].as_str().unwrap_or_default(),
                    ))
                }
                "splitRelatedRecordIdsToMigrateAndSoftDelete" => {
                    let result = split_related_record_ids_to_migrate_and_soft_delete(
                        &many(&input["relatedRecordsOfRecordsToDelete"]),
                        &many(&input["relatedRecordsOfPriorityRecord"]),
                        &column_groups(&input["duplicateKeyColumnGroups"]),
                    );
                    let tagged = |values: &[MergeValue]| {
                        Value::Array(values.iter().map(MergeValue::to_tagged).collect())
                    };
                    json!({
                        "idsToMigrate": tagged(&result.ids_to_migrate),
                        "idsToSoftDelete": tagged(&result.ids_to_soft_delete)
                    })
                }
                "findRecordKeysChangedByMerge" => json!(find_record_keys_changed_by_merge(
                    &one(&input["mergedData"]),
                    &one(&input["priorityRecord"]),
                    &input["recordKeys"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .map(|k| k.as_str().unwrap_or_default().to_string())
                        .collect::<Vec<_>>()
                )),
                other => return Outcome::Unsupported(format!("function {other:?}")),
            };
            Outcome::Output(output)
        });
        assert_eq!(stats.replayed, 791);
        assert_eq!(stats.not_expressible, 0);
    }
}
