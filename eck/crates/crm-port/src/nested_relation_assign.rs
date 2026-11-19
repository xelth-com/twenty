//! Q-028 `nested_relation_assign`: attaching nested relation rows to their parents.
//!
//! Ports, all under
//! `packages/twenty-server/src/engine/api/common/common-nested-relations-processor/utils/`:
//! `get-unique-relation-ids.util.ts` -> [`get_unique_relation_ids`],
//! `assign-many-to-one-relation-records.util.ts` -> [`assign_many_to_one_relation_records`],
//! `assign-one-to-many-relation-records.util.ts` -> [`assign_one_to_many_relation_records`]
//! (`create-concurrency-limiter`, async, is not ported). Upstream mutates the parent records in place;
//! here the parents come back as new values.
//!
//! JS `Map` / `Set` keys are compared with SameValueZero, which [`MapKey`] reproduces for JSON values:
//! `1` and `1.0` are one key, `1` and `"1"` are not, `null` and an ABSENT property (`undefined`) are
//! two keys (so an absent join column matches a relation record that has no `id`), and an object or an
//! array is a distinct reference every time: two equal-looking object ids never match and are never
//! de-duplicated. `isDefined` is `!isUndefined && !isNull` (twenty-shared `isDefined.ts:3-5`).
//!
//! Replayed: `nested-relation-assign.json`, upstream's real functions (the mutated parents are the
//! output). Not covered: records that are not JSON objects (JS would read their properties as
//! `undefined`, or throw on `null`; here they have no properties), a symbol or bigint id.

use serde_json::{Map, Value};

/// A JS `Map` / `Set` key (SameValueZero) of a JSON value or of `undefined`.
#[derive(Debug, Clone, PartialEq)]
enum MapKey {
    Undefined,
    Null,
    Bool(bool),
    /// The bits of the number, `-0` folded into `0`.
    Number(u64),
    String(String),
    /// An object or array: a reference, equal only to itself (never to another JSON value).
    Reference(usize),
}

/// Makes the keys of one `Map` / `Set`: references get a fresh number each.
#[derive(Default)]
struct KeyMaker {
    references: usize,
}

impl KeyMaker {
    fn key(&mut self, value: Option<&Value>) -> MapKey {
        match value {
            None => MapKey::Undefined,
            Some(Value::Null) => MapKey::Null,
            Some(Value::Bool(boolean)) => MapKey::Bool(*boolean),
            Some(Value::Number(number)) => {
                let number = number.as_f64().unwrap_or(f64::NAN);
                MapKey::Number(if number == 0.0 { 0 } else { number.to_bits() })
            }
            Some(Value::String(text)) => MapKey::String(text.clone()),
            Some(Value::Array(_) | Value::Object(_)) => {
                self.references += 1;
                MapKey::Reference(self.references)
            }
        }
    }
}

/// `record[name]`: only an object has properties here.
fn property<'a>(record: &'a Value, name: &str) -> Option<&'a Value> {
    match record {
        Value::Object(map) => map.get(name),
        _ => None,
    }
}

/// `record` with `record[name] = value` (an existing key keeps its position, a new key goes last).
fn with_property(record: &Value, name: &str, value: Value) -> Value {
    let mut map = match record {
        Value::Object(map) => map.clone(),
        _ => Map::new(),
    };
    map.insert(name.to_string(), value);
    Value::Object(map)
}

/// `getUniqueRelationIds`: `[...new Set(records.map(r => r[idField]).filter(isDefined))]`: the defined
/// join values, each once (first occurrence order), nullish ones dropped.
pub fn get_unique_relation_ids(records: &[Value], id_field: &str) -> Vec<Value> {
    let mut keys = KeyMaker::default();
    let mut seen: Vec<MapKey> = Vec::new();
    let mut ids: Vec<Value> = Vec::new();
    for record in records {
        let Some(value) = property(record, id_field).filter(|v| !v.is_null()) else {
            continue;
        };
        let key = keys.key(Some(value));
        if !seen.contains(&key) {
            seen.push(key);
            ids.push(value.clone());
        }
    }
    ids
}

/// `assignManyToOneRelationRecords`: every parent gets `parent[sourceFieldName]`: the related record
/// whose `id` equals `parent[parentRecordJoinColumnName]` (the FIRST of several with the same id), or
/// `null` when there is none. A related record whose `deletedAt` is defined gives `null` for the
/// relation AND for the join column; otherwise `deletedAt` is stripped from the related record unless
/// `selectedFields.deletedAt === true`. `selected_fields` is `Option<&Value>` (`undefined` / `null`
/// are read as "not selected": `selectedFields?.deletedAt`).
pub fn assign_many_to_one_relation_records(
    parent_records: &[Value],
    relation_records: &[Value],
    source_field_name: &str,
    parent_record_join_column_name: &str,
    selected_fields: Option<&Value>,
) -> Vec<Value> {
    let mut keys = KeyMaker::default();
    // the Map: first record per key wins (`has` then `set`)
    let mut relation_record_by_id: Vec<(MapKey, &Value)> = Vec::new();
    for relation_record in relation_records {
        let key = keys.key(property(relation_record, "id"));
        if relation_record_by_id.iter().any(|(k, _)| *k == key) {
            continue;
        }
        relation_record_by_id.push((key, relation_record));
    }
    let deleted_at_selected = matches!(
        selected_fields.and_then(|fields| property(fields, "deletedAt")),
        Some(Value::Bool(true))
    );

    parent_records
        .iter()
        .map(|parent_record| {
            let key = keys.key(property(parent_record, parent_record_join_column_name));
            let matched_relation = relation_record_by_id
                .iter()
                .find(|(k, _)| *k == key)
                .map(|(_, record)| *record);
            let Some(matched_relation) = matched_relation else {
                return with_property(parent_record, source_field_name, Value::Null);
            };
            if property(matched_relation, "deletedAt").is_some_and(|v| !v.is_null()) {
                let cleared = with_property(parent_record, source_field_name, Value::Null);
                return with_property(&cleared, parent_record_join_column_name, Value::Null);
            }
            if deleted_at_selected {
                return with_property(parent_record, source_field_name, matched_relation.clone());
            }
            // `const { deletedAt: _, ...relationWithoutDeletedAt } = matchedRelation`
            let without_deleted_at: Map<String, Value> = match matched_relation {
                Value::Object(map) => map
                    .iter()
                    .filter(|(name, _)| name.as_str() != "deletedAt")
                    .map(|(name, value)| (name.clone(), value.clone()))
                    .collect(),
                _ => Map::new(),
            };
            with_property(
                parent_record,
                source_field_name,
                Value::Object(without_deleted_at),
            )
        })
        .collect()
}

/// `assignOneToManyRelationRecords`: every parent gets `parent[sourceFieldName]`: the list of related
/// records whose `relatedRecordJoinColumnName` equals `parent.id`, in their original order (an empty
/// list when none), as its own array.
pub fn assign_one_to_many_relation_records(
    parent_records: &[Value],
    relation_records: &[Value],
    source_field_name: &str,
    related_record_join_column_name: &str,
) -> Vec<Value> {
    let mut keys = KeyMaker::default();
    let mut relation_records_by_parent_id: Vec<(MapKey, Vec<&Value>)> = Vec::new();
    for relation_record in relation_records {
        let key = keys.key(property(relation_record, related_record_join_column_name));
        match relation_records_by_parent_id
            .iter_mut()
            .find(|(k, _)| *k == key)
        {
            Some((_, records)) => records.push(relation_record),
            None => relation_records_by_parent_id.push((key, vec![relation_record])),
        }
    }
    parent_records
        .iter()
        .map(|parent_record| {
            let key = keys.key(property(parent_record, "id"));
            let records: Vec<Value> = relation_records_by_parent_id
                .iter()
                .find(|(k, _)| *k == key)
                .map(|(_, records)| records.iter().map(|r| (*r).clone()).collect())
                .unwrap_or_default();
            with_property(parent_record, source_field_name, Value::Array(records))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn assign_activities(parents: &[Value], children: &[Value]) -> Vec<Value> {
        assign_one_to_many_relation_records(parents, children, "activities", "opportunityId")
    }

    fn assign_companies(parents: &[Value], companies: &[Value], selected: Value) -> Vec<Value> {
        assign_many_to_one_relation_records(
            parents,
            companies,
            "company",
            "companyId",
            Some(&selected),
        )
    }

    // ---- assign-relation-records.util.spec.ts: 7 cases -------------------------------------------

    #[test]
    fn attaches_only_matching_children_in_their_original_order() {
        let parents = [
            json!({"id": "first"}),
            json!({"id": "second"}),
            json!({"id": "empty"}),
        ];
        let children = [
            json!({"id": "activity-1", "opportunityId": "second"}),
            json!({"id": "activity-2", "opportunityId": "first"}),
            json!({"id": "activity-3", "opportunityId": "other"}),
            json!({"id": "activity-4", "opportunityId": "second"}),
            json!({"id": "activity-5", "opportunityId": null}),
        ];
        assert_eq!(
            assign_activities(&parents, &children),
            vec![
                json!({"id": "first", "activities": [children[1]]}),
                json!({"id": "second", "activities": [children[0], children[3]]}),
                json!({"id": "empty", "activities": []}),
            ]
        );
    }

    #[test]
    fn gives_each_parent_its_own_collection_including_repeated_parent_ids() {
        let parents = [
            json!({"id": "first"}),
            json!({"id": "first"}),
            json!({"id": "empty-1"}),
            json!({"id": "empty-2"}),
        ];
        let child = json!({"id": "activity", "opportunityId": "first"});
        let mut result = assign_activities(&parents, std::slice::from_ref(&child));
        // parents[0].activities.push({ id: 'new' }); parents[2].activities.push({ id: 'another' })
        result[0]["activities"]
            .as_array_mut()
            .unwrap()
            .push(json!({"id": "new"}));
        result[2]["activities"]
            .as_array_mut()
            .unwrap()
            .push(json!({"id": "another"}));
        assert_eq!(result[1]["activities"], json!([child]));
        assert_eq!(result[3]["activities"], json!([]));
    }

    #[test]
    fn returns_empty_collections_when_no_related_records_are_available() {
        let parents = [json!({"id": "first"}), json!({"id": "second"})];
        assert_eq!(
            assign_activities(&parents, &[]),
            vec![
                json!({"id": "first", "activities": []}),
                json!({"id": "second", "activities": []}),
            ]
        );
    }

    #[test]
    fn matches_shared_to_one_records_and_retains_the_first_duplicate_result() {
        let parents = [
            json!({"id": "first", "companyId": "company"}),
            json!({"id": "second", "companyId": "company"}),
        ];
        let company = json!({"id": "company", "name": "Original", "deletedAt": null});
        let result = assign_companies(
            &parents,
            &[
                company.clone(),
                json!({"id": "company", "name": "Duplicate"}),
            ],
            json!({}),
        );
        assert_eq!(
            result,
            vec![
                json!({"id": "first", "companyId": "company", "company": {"id": "company", "name": "Original"}}),
                json!({"id": "second", "companyId": "company", "company": {"id": "company", "name": "Original"}}),
            ]
        );
        assert_eq!(company["deletedAt"], Value::Null);
    }

    #[test]
    fn keeps_an_explicitly_selected_deleted_at_field_on_an_active_relation() {
        let parents = [json!({"id": "first", "companyId": "company"})];
        let company = json!({"id": "company", "deletedAt": null});
        assert_eq!(
            assign_companies(
                &parents,
                std::slice::from_ref(&company),
                json!({"deletedAt": true})
            ),
            vec![json!({"id": "first", "companyId": "company", "company": company})]
        );
    }

    #[test]
    fn clears_both_the_relation_and_foreign_key_for_a_deleted_related_record() {
        let parents = [json!({"id": "first", "companyId": "company"})];
        assert_eq!(
            assign_companies(
                &parents,
                &[json!({"id": "company", "deletedAt": "2026-01-01"})],
                json!({})
            ),
            vec![json!({"id": "first", "companyId": null, "company": null})]
        );
    }

    #[test]
    fn keeps_missing_foreign_keys_intact_while_returning_null_relations() {
        let parents = [
            json!({"id": "first", "companyId": "missing"}),
            json!({"id": "second", "companyId": null}),
            json!({"id": "third"}),
        ];
        assert_eq!(
            assign_companies(&parents, &[json!({"id": "other"})], json!({})),
            vec![
                json!({"id": "first", "companyId": "missing", "company": null}),
                json!({"id": "second", "companyId": null, "company": null}),
                json!({"id": "third", "company": null}),
            ]
        );
    }

    // ---- get-unique-relation-ids.util.spec.ts: 4 cases -------------------------------------------

    fn build_records(target_company_ids: &[Option<Value>]) -> Vec<Value> {
        target_company_ids
            .iter()
            .enumerate()
            .map(|(index, target)| {
                let mut record = json!({
                    "id": format!("record-{index}"),
                    "createdAt": "2024-01-01T00:00:00.000Z",
                    "updatedAt": "2024-01-01T00:00:00.000Z",
                    "deletedAt": null,
                });
                if let Some(value) = target {
                    record["targetCompanyId"] = value.clone();
                }
                record
            })
            .collect()
    }

    #[test]
    fn unique_ids_drop_nullish_join_column_values() {
        let records = build_records(&[
            Some(json!("company-1")),
            Some(Value::Null),
            None,
            Some(json!("company-2")),
        ]);
        assert_eq!(
            get_unique_relation_ids(&records, "targetCompanyId"),
            vec![json!("company-1"), json!("company-2")]
        );
    }
    #[test]
    fn unique_ids_return_no_id_when_the_join_column_is_unset_on_every_record() {
        let records = build_records(&[Some(Value::Null), Some(Value::Null), Some(Value::Null)]);
        assert!(get_unique_relation_ids(&records, "targetCompanyId").is_empty());
    }
    #[test]
    fn unique_ids_deduplicate_repeated_ids() {
        let records = build_records(&[
            Some(json!("company-1")),
            Some(json!("company-1")),
            Some(json!("company-2")),
        ]);
        assert_eq!(
            get_unique_relation_ids(&records, "targetCompanyId"),
            vec![json!("company-1"), json!("company-2")]
        );
    }
    #[test]
    fn unique_ids_return_no_id_for_an_empty_record_list() {
        assert!(get_unique_relation_ids(&[], "targetCompanyId").is_empty());
    }

    // ---- own tests -------------------------------------------------------------------------------

    #[test]
    fn same_value_zero_keys() {
        // 1 and 1.0 match, 1 and "1" do not
        let parents = [json!({"companyId": 1})];
        assert_eq!(
            assign_companies(&parents, &[json!({"id": 1.0})], json!({}))[0]["company"],
            json!({"id": 1.0})
        );
        assert_eq!(
            assign_companies(&[json!({"companyId": "1"})], &[json!({"id": 1})], json!({}))[0]
                ["company"],
            Value::Null
        );
        // an absent join column is `undefined` and matches a relation record without an id
        assert_eq!(
            assign_companies(&[json!({})], &[json!({"name": "x"})], json!({}))[0]["company"],
            json!({"name": "x"})
        );
        // equal-looking object ids are different references: no match, no de-duplication
        assert_eq!(
            assign_companies(
                &[json!({"companyId": {"x": 1}})],
                &[json!({"id": {"x": 1}})],
                json!({})
            )[0]["company"],
            Value::Null
        );
        assert_eq!(
            get_unique_relation_ids(
                &[
                    json!({"k": []}),
                    json!({"k": []}),
                    json!({"k": 0}),
                    json!({"k": 0.0})
                ],
                "k"
            ),
            vec![json!([]), json!([]), json!(0)]
        );
    }

    #[test]
    fn selected_fields_undefined_null_or_not_true_strip_deleted_at() {
        let parents = [json!({"companyId": "c"})];
        let company = json!({"id": "c", "deletedAt": null, "name": "n"});
        for selected in [
            None,
            Some(Value::Null),
            Some(json!({"deletedAt": false})),
            Some(json!({"deletedAt": "true"})),
        ] {
            let result = assign_many_to_one_relation_records(
                &parents,
                std::slice::from_ref(&company),
                "company",
                "companyId",
                selected.as_ref(),
            );
            assert_eq!(result[0]["company"], json!({"id": "c", "name": "n"}));
        }
    }

    #[test]
    fn empty_lists_never_panic() {
        assert!(assign_many_to_one_relation_records(&[], &[], "a", "b", None).is_empty());
        assert!(assign_one_to_many_relation_records(&[], &[json!({})], "a", "b").is_empty());
        assert_eq!(
            assign_one_to_many_relation_records(&[json!({})], &[], "a", "b"),
            vec![json!({"a": []})]
        );
    }

    #[test]
    fn golden_nested_relation_assign() {
        use crate::golden::{self, clean, tag, Outcome};

        let golden = golden::load(include_str!(
            "../../../contract/js-golden/nested-relation-assign.json"
        ));
        let stats = golden::replay("nested-relation-assign", &golden, |row| {
            let records = |key: &str| -> Result<Vec<Value>, String> {
                match clean(&row.input[key])? {
                    Some(Value::Array(items)) => Ok(items),
                    _ => Err(format!("{key} is not an array")),
                }
            };
            let text = |key: &str| row.input[key].as_str().unwrap_or_default().to_string();
            let output = match row.function.as_deref().unwrap_or_default() {
                "getUniqueRelationIds" => {
                    let records = match records("records") {
                        Ok(records) => records,
                        Err(why) => return Outcome::Unsupported(why),
                    };
                    Value::Array(get_unique_relation_ids(&records, &text("idField")))
                }
                "assignManyToOneRelationRecords" => {
                    let (parents, relations) =
                        match (records("parentRecords"), records("relationRecords")) {
                            (Ok(p), Ok(r)) => (p, r),
                            _ => return Outcome::Unsupported("records".into()),
                        };
                    let selected = match row.input.get("selectedFields") {
                        None => None,
                        Some(value) if tag(value) == Some("undefined") => None,
                        Some(value) => Some(value.clone()),
                    };
                    Value::Array(assign_many_to_one_relation_records(
                        &parents,
                        &relations,
                        &text("sourceFieldName"),
                        &text("parentRecordJoinColumnName"),
                        selected.as_ref(),
                    ))
                }
                "assignOneToManyRelationRecords" => {
                    let (parents, relations) =
                        match (records("parentRecords"), records("relationRecords")) {
                            (Ok(p), Ok(r)) => (p, r),
                            _ => return Outcome::Unsupported("records".into()),
                        };
                    Value::Array(assign_one_to_many_relation_records(
                        &parents,
                        &relations,
                        &text("sourceFieldName"),
                        &text("relatedRecordJoinColumnName"),
                    ))
                }
                other => return Outcome::Unsupported(format!("function {other:?}")),
            };
            Outcome::Output(output)
        });
        assert_eq!(stats.replayed, 555);
    }
}
