//! Q-016 `cursor_keyset_filter`: the keyset filter that selects the page
//! after (or before) a decoded cursor.
//!
//! Ports, file by file (all under `packages/twenty-server/src/engine/api/utils/`):
//!
//! - `build-cursor-keyset-condition.util.ts` ->
//!   [`build_cursor_keyset_condition`]
//! - `build-cursor-leaf-where-condition.util.ts` ->
//!   [`build_cursor_leaf_where_condition`]
//! - `compute-cursor-arg-filter.util.ts` -> [`compute_cursor_arg_filter`]
//!
//! The output is a JSON filter (`{or: [{and: [...]}]}`), exactly what
//! WP-032's compiler will consume: keep the JSON shape byte-for-byte. Note
//! the asymmetry ported as written: ascending uses the strict `gtStrict`
//! while descending uses the plain `lt`. A cursor missing a leaf value
//! fails loudly (upstream #24333): continuing on the remaining leaves
//! silently skips records.

use crate::port_errors::{
    GraphqlQueryRunnerException, GraphqlQueryRunnerExceptionCode, PortError, STANDARD_ERROR_MESSAGE,
};
use crate::query_constants::{get_effective_scan_order, OrderByDirection};
use crate::resolve_order_by_leaves::{
    check_if_leaf_can_carry_cursor_value, get_cursor_value_for_leaf, resolve_order_by_leaves,
    OrderByLeaf, OrderByLeafKind, ResolveOrderByContext,
};
use serde_json::{Map, Value};

/// `buildCursorKeysetCondition`. `None` is upstream's `null`: the cursor
/// sits in the trailing NULL block and callers drop the or-branch, relying
/// on tie-breakers. The leaf condition builders receive the leaf filter as
/// a JSON object (`{gtStrict: value}`); the default null check derives
/// from the leaf condition with the STRICT `isStrictly` operator (`is` or
/// `eq` would widen empty values in a way that does not mirror the SQL
/// scan order).
pub fn build_cursor_keyset_condition(
    cursor_value: &Value,
    order_by_direction: OrderByDirection,
    is_forward_pagination: bool,
    is_equality_condition: bool,
    can_field_hold_null_value: bool,
    build_leaf_condition: &dyn Fn(Value) -> Value,
    build_null_check_condition: Option<&dyn Fn(bool) -> Value>,
) -> Option<Value> {
    let null_check = |is_null: bool| -> Value {
        match build_null_check_condition {
            Some(builder) => builder(is_null),
            None => build_leaf_condition(Value::Object(single(
                "isStrictly",
                Value::String(if is_null { "NULL" } else { "NOT_NULL" }.to_string()),
            ))),
        }
    };

    if is_equality_condition {
        return Some(if cursor_value.is_null() {
            null_check(true)
        } else {
            build_leaf_condition(Value::Object(single("eqStrict", cursor_value.clone())))
        });
    }

    let scan_order = get_effective_scan_order(order_by_direction, is_forward_pagination);

    if cursor_value.is_null() {
        return if scan_order.are_nulls_scanned_last {
            None
        } else {
            Some(null_check(false))
        };
    }

    let operator = if scan_order.is_ascending {
        "gtStrict"
    } else {
        "lt"
    };
    let main_condition =
        build_leaf_condition(Value::Object(single(operator, cursor_value.clone())));

    if scan_order.are_nulls_scanned_last && can_field_hold_null_value {
        return Some(Value::Object(single(
            "or",
            Value::Array(vec![main_condition, null_check(true)]),
        )));
    }

    Some(main_condition)
}

fn single(key: &str, value: Value) -> Map<String, Value> {
    let mut map = Map::new();
    map.insert(key.to_string(), value);
    map
}

/// `checkIfLeafCanHoldNullValue`: any nullable column can hold NULL
/// whatever its type (empty text is stored as NULL); composite sub-columns
/// and joined columns have no nullability metadata, and a needless IS NULL
/// branch would match nothing.
fn check_if_leaf_can_hold_null_value(leaf: &OrderByLeaf<'_>) -> bool {
    match leaf.kind {
        OrderByLeafKind::Scalar => leaf.field_metadata.is_nullable,
        _ => true,
    }
}

fn nest_under_path(path: &[String], leaf_filter: Value) -> Value {
    let mut nested = leaf_filter;
    for key in path.iter().rev() {
        nested = Value::Object(single(key, nested));
    }
    nested
}

/// `buildCursorLeafWhereCondition`: the path's filter nesting resolves
/// against the column the ordering uses (relations via their LEFT JOIN).
pub fn build_cursor_leaf_where_condition(
    leaf: &OrderByLeaf<'_>,
    cursor_value: &Value,
    is_forward_pagination: bool,
    is_equality_condition: bool,
) -> Option<Value> {
    let path: Vec<String> = leaf.path.clone();
    build_cursor_keyset_condition(
        cursor_value,
        leaf.direction,
        is_forward_pagination,
        is_equality_condition,
        check_if_leaf_can_hold_null_value(leaf),
        &|leaf_filter| nest_under_path(&path, leaf_filter),
        None,
    )
}

/// `computeCursorArgFilter`: the OR-over-leaves keyset filter, one
/// and-branch per leaf — the earlier leaves' equalities plus this leaf's
/// strict comparison.
pub fn compute_cursor_arg_filter(
    cursor: &Map<String, Value>,
    order_by: &[Value],
    context: &ResolveOrderByContext<'_>,
    is_forward_pagination: bool,
) -> Result<Vec<Value>, PortError> {
    let leaves: Vec<OrderByLeaf<'_>> = resolve_order_by_leaves(Some(order_by), context, true)?
        .into_iter()
        .filter(|leaf| check_if_leaf_can_carry_cursor_value(leaf))
        .collect();

    let mut leaves_with_cursor_values: Vec<(&OrderByLeaf<'_>, Value)> = Vec::new();
    for leaf in &leaves {
        let cursor_value = get_cursor_value_for_leaf(cursor, leaf);

        let cursor_value = cursor_value.ok_or_else(|| {
            PortError::GraphqlQueryRunner(GraphqlQueryRunnerException::new(
                format!(
                    "Cursor is missing the value for orderBy field \"{}\": it was encoded for a different orderBy. Restart pagination without a cursor.",
                    leaf.path.join(".")
                ),
                GraphqlQueryRunnerExceptionCode::InvalidCursor,
                STANDARD_ERROR_MESSAGE,
            ))
        })?;

        leaves_with_cursor_values.push((leaf, cursor_value.clone()));
    }

    let equality_conditions: Vec<Value> = leaves_with_cursor_values
        .iter()
        .map(|(leaf, cursor_value)| {
            build_cursor_leaf_where_condition(leaf, cursor_value, is_forward_pagination, true)
                .expect("equality branch never returns null")
        })
        .collect();

    let mut result: Vec<Value> = Vec::new();
    for (index, (leaf, cursor_value)) in leaves_with_cursor_values.iter().enumerate() {
        let main_condition =
            build_cursor_leaf_where_condition(leaf, cursor_value, is_forward_pagination, false);

        let Some(main_condition) = main_condition else {
            continue;
        };

        let mut and_conditions: Vec<Value> = equality_conditions[..index].to_vec();
        and_conditions.push(main_condition);

        if and_conditions.len() == 1 {
            result.push(and_conditions[0].clone());
        } else {
            result.push(Value::Object(single("and", Value::Array(and_conditions))));
        }
    }

    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::port_metadata::{
        PortFieldMetadata, PortFieldSettings, PortObjectMetadata, RelationType,
    };
    use crm_core::metadata::FieldType;
    use serde_json::json;
    use std::collections::HashMap;

    struct Fixture {
        field_by_id: HashMap<String, PortFieldMetadata>,
        object_by_id: HashMap<String, PortObjectMetadata>,
        root_object: PortObjectMetadata,
    }

    fn field(id: &str, name: &str, field_type: FieldType, is_nullable: bool) -> PortFieldMetadata {
        PortFieldMetadata {
            id: id.to_string(),
            universal_identifier: id.to_string(),
            name: name.to_string(),
            object_metadata_id: "object-id".to_string(),
            field_type,
            is_nullable,
            relation_target_object_metadata_id: None,
            morph_id: None,
            settings: PortFieldSettings::default(),
        }
    }

    fn fixture() -> Fixture {
        let mut company_field = field("company-id", "company", FieldType::Relation, true);
        company_field.relation_target_object_metadata_id = Some("company-object-id".to_string());
        company_field.settings.relation_type = Some(RelationType::ManyToOne);

        let mut company_name_field = field("company-name-id", "name", FieldType::Text, true);
        company_name_field.object_metadata_id = "company-object-id".to_string();
        let mut company_contact_name_field = field(
            "company-contactname-id",
            "contactName",
            FieldType::FullName,
            true,
        );
        company_contact_name_field.object_metadata_id = "company-object-id".to_string();

        let mut field_by_id = HashMap::new();
        for field in [
            field("name-id", "name", FieldType::Text, true),
            field("age-id", "age", FieldType::Number, true),
            field("fullname-id", "fullName", FieldType::FullName, true),
            field("id-id", "id", FieldType::Uuid, false),
            field("closedate-id", "closeDate", FieldType::DateTime, true),
            company_field,
            company_name_field,
            company_contact_name_field,
        ] {
            field_by_id.insert(field.id.clone(), field);
        }

        let root_object = PortObjectMetadata {
            id: "object-id".to_string(),
            name_singular: "person".to_string(),
            field_ids: vec![
                "name-id".into(),
                "age-id".into(),
                "fullname-id".into(),
                "id-id".into(),
                "closedate-id".into(),
                "company-id".into(),
            ],
        };
        let company_object = PortObjectMetadata {
            id: "company-object-id".to_string(),
            name_singular: "company".to_string(),
            field_ids: vec!["company-name-id".into(), "company-contactname-id".into()],
        };
        let object_by_id = HashMap::from([
            ("object-id".to_string(), root_object.clone()),
            ("company-object-id".to_string(), company_object),
        ]);

        Fixture {
            field_by_id,
            object_by_id,
            root_object,
        }
    }

    impl Fixture {
        fn compute(
            &self,
            cursor: Value,
            order_by: &[Value],
            is_forward: bool,
        ) -> Result<Vec<Value>, PortError> {
            let context = ResolveOrderByContext {
                object: &self.root_object,
                field_by_id: &self.field_by_id,
                object_by_id: Some(&self.object_by_id),
                assert_field_is_readable: None,
            };
            compute_cursor_arg_filter(cursor.as_object().unwrap(), order_by, &context, is_forward)
        }
    }

    // 'basic cursor filtering': 3 its.
    #[test]
    fn spec_empty_cursor_gives_empty_result() {
        let fixture = fixture();
        assert_eq!(
            fixture.compute(json!({}), &[], true).unwrap(),
            Vec::<Value>::new()
        );
    }

    #[test]
    fn spec_forward_single_field() {
        let fixture = fixture();
        let result = fixture
            .compute(
                json!({"name": "John"}),
                &[json!({"name": "AscNullsLast"})],
                true,
            )
            .unwrap();
        assert_eq!(
            result,
            vec![json!({"or": [{"name": {"gtStrict": "John"}}, {"name": {"isStrictly": "NULL"}}]})]
        );
    }

    #[test]
    fn spec_backward_single_field() {
        let fixture = fixture();
        let result = fixture
            .compute(
                json!({"name": "John"}),
                &[json!({"name": "AscNullsLast"})],
                false,
            )
            .unwrap();
        assert_eq!(result, vec![json!({"name": {"lt": "John"}})]);
    }

    // 'multiple fields': 1 it.
    #[test]
    fn spec_multiple_fields_forward() {
        let fixture = fixture();
        let result = fixture
            .compute(
                json!({"name": "John", "age": 30}),
                &[
                    json!({"name": "AscNullsLast"}),
                    json!({"age": "DescNullsLast"}),
                ],
                true,
            )
            .unwrap();
        assert_eq!(
            result,
            vec![
                json!({"or": [{"name": {"gtStrict": "John"}}, {"name": {"isStrictly": "NULL"}}]}),
                json!({"and": [
                    {"name": {"eqStrict": "John"}},
                    {"or": [{"age": {"lt": 30}}, {"age": {"isStrictly": "NULL"}}]}
                ]}),
            ]
        );
    }

    // 'composite field handling': 4 its.
    #[test]
    fn spec_full_name_composite_proper_ordering() {
        let fixture = fixture();
        let result = fixture
            .compute(
                json!({"fullName": {"firstName": "John", "lastName": "Doe"}}),
                &[json!({"fullName": {"firstName": "AscNullsLast", "lastName": "AscNullsLast"}})],
                true,
            )
            .unwrap();
        assert_eq!(
            result,
            vec![
                json!({"or": [
                    {"fullName": {"firstName": {"gtStrict": "John"}}},
                    {"fullName": {"firstName": {"isStrictly": "NULL"}}}
                ]}),
                json!({"and": [
                    {"fullName": {"firstName": {"eqStrict": "John"}}},
                    {"or": [
                        {"fullName": {"lastName": {"gtStrict": "Doe"}}},
                        {"fullName": {"lastName": {"isStrictly": "NULL"}}}
                    ]}
                ]}),
            ]
        );
    }

    #[test]
    fn spec_single_property_composite() {
        let fixture = fixture();
        let result = fixture
            .compute(
                json!({"fullName": {"firstName": "John"}}),
                &[json!({"fullName": {"firstName": "AscNullsLast"}})],
                true,
            )
            .unwrap();
        assert_eq!(
            result,
            vec![json!({"or": [
                {"fullName": {"firstName": {"gtStrict": "John"}}},
                {"fullName": {"firstName": {"isStrictly": "NULL"}}}
            ]})]
        );
    }

    #[test]
    fn spec_dotted_composite_cursor_keys() {
        let fixture = fixture();
        let result = fixture
            .compute(
                json!({"fullName.firstName": "John", "fullName.lastName": "Doe"}),
                &[json!({"fullName": {"firstName": "AscNullsLast", "lastName": "AscNullsLast"}})],
                true,
            )
            .unwrap();
        assert_eq!(
            result,
            vec![
                json!({"or": [
                    {"fullName": {"firstName": {"gtStrict": "John"}}},
                    {"fullName": {"firstName": {"isStrictly": "NULL"}}}
                ]}),
                json!({"and": [
                    {"fullName": {"firstName": {"eqStrict": "John"}}},
                    {"or": [
                        {"fullName": {"lastName": {"gtStrict": "Doe"}}},
                        {"fullName": {"lastName": {"isStrictly": "NULL"}}}
                    ]}
                ]}),
            ]
        );
    }

    #[test]
    fn spec_composite_backward() {
        let fixture = fixture();
        let result = fixture
            .compute(
                json!({"fullName": {"firstName": "John", "lastName": "Doe"}}),
                &[json!({"fullName": {"firstName": "AscNullsLast", "lastName": "AscNullsLast"}})],
                false,
            )
            .unwrap();
        assert_eq!(
            result,
            vec![
                json!({"fullName": {"firstName": {"lt": "John"}}}),
                json!({"and": [
                    {"fullName": {"firstName": {"eqStrict": "John"}}},
                    {"fullName": {"lastName": {"lt": "Doe"}}}
                ]}),
            ]
        );
    }

    // 'error handling': 2 its.
    #[test]
    fn spec_throws_for_invalid_field_metadata() {
        let fixture = fixture();
        let error = fixture
            .compute(
                json!({"invalidField": "value"}),
                &[json!({"invalidField": "AscNullsLast"})],
                true,
            )
            .unwrap_err();
        assert!(matches!(
            error,
            PortError::GraphqlQueryRunner(e) if e.code() == &GraphqlQueryRunnerExceptionCode::FieldNotFound
        ));
    }

    #[test]
    fn spec_throws_for_missing_order_by_entry() {
        let fixture = fixture();
        let error = fixture
            .compute(
                json!({"name": "John"}),
                &[json!({"age": "AscNullsLast"})],
                true,
            )
            .unwrap_err();
        assert!(matches!(
            error,
            PortError::GraphqlQueryRunner(e) if e.code() == &GraphqlQueryRunnerExceptionCode::InvalidCursor
        ));
    }

    // 'null-aware filtering on nullable fields': 6 its.
    #[test]
    fn spec_includes_the_null_block_when_nulls_scan_after() {
        let fixture = fixture();
        let result = fixture
            .compute(
                json!({"closeDate": "2026-01-01T00:00:00Z"}),
                &[json!({"closeDate": "AscNullsLast"})],
                true,
            )
            .unwrap();
        assert_eq!(
            result,
            vec![json!({"or": [
                {"closeDate": {"gtStrict": "2026-01-01T00:00:00Z"}},
                {"closeDate": {"isStrictly": "NULL"}}
            ]})]
        );
    }

    #[test]
    fn spec_no_null_block_when_nulls_scan_before() {
        let fixture = fixture();
        let result = fixture
            .compute(
                json!({"closeDate": "2026-01-01T00:00:00Z"}),
                &[json!({"closeDate": "AscNullsFirst"})],
                true,
            )
            .unwrap();
        assert_eq!(
            result,
            vec![json!({"closeDate": {"gtStrict": "2026-01-01T00:00:00Z"}})]
        );
    }

    #[test]
    fn spec_tie_breaks_inside_a_trailing_null_block() {
        let fixture = fixture();
        let result = fixture
            .compute(
                json!({"closeDate": null, "id": "uuid-1"}),
                &[
                    json!({"closeDate": "AscNullsLast"}),
                    json!({"id": "AscNullsFirst"}),
                ],
                true,
            )
            .unwrap();
        assert_eq!(
            result,
            vec![json!({"and": [
                {"closeDate": {"isStrictly": "NULL"}},
                {"id": {"gtStrict": "uuid-1"}}
            ]})]
        );
    }

    #[test]
    fn spec_advances_into_the_non_null_region_from_a_leading_null_block() {
        let fixture = fixture();
        let result = fixture
            .compute(
                json!({"closeDate": null, "id": "uuid-1"}),
                &[
                    json!({"closeDate": "AscNullsFirst"}),
                    json!({"id": "AscNullsFirst"}),
                ],
                true,
            )
            .unwrap();
        assert_eq!(
            result,
            vec![
                json!({"closeDate": {"isStrictly": "NOT_NULL"}}),
                json!({"and": [
                    {"closeDate": {"isStrictly": "NULL"}},
                    {"id": {"gtStrict": "uuid-1"}}
                ]}),
            ]
        );
    }

    #[test]
    fn spec_swaps_the_null_block_side_for_backward() {
        let fixture = fixture();
        let result = fixture
            .compute(
                json!({"closeDate": "2026-01-01T00:00:00Z"}),
                &[json!({"closeDate": "AscNullsFirst"})],
                false,
            )
            .unwrap();
        assert_eq!(
            result,
            vec![json!({"or": [
                {"closeDate": {"lt": "2026-01-01T00:00:00Z"}},
                {"closeDate": {"isStrictly": "NULL"}}
            ]})]
        );
    }

    #[test]
    fn spec_no_null_block_for_non_nullable_fields() {
        let fixture = fixture();
        let result = fixture
            .compute(
                json!({"id": "uuid-1"}),
                &[json!({"id": "AscNullsLast"})],
                true,
            )
            .unwrap();
        assert_eq!(result, vec![json!({"id": {"gtStrict": "uuid-1"}})]);
    }

    // 'cursor and orderBy mismatch guard': 3 its.
    #[test]
    fn spec_throws_when_a_scalar_value_is_missing() {
        let fixture = fixture();
        let error = fixture
            .compute(
                json!({"id": "uuid-1"}),
                &[
                    json!({"closeDate": "AscNullsLast"}),
                    json!({"id": "AscNullsFirst"}),
                ],
                true,
            )
            .unwrap_err();
        assert_eq!(
            error.message(),
            "Cursor is missing the value for orderBy field \"closeDate\": it was encoded for a different orderBy. Restart pagination without a cursor."
        );
    }

    #[test]
    fn spec_throws_when_a_composite_sub_field_is_missing() {
        let fixture = fixture();
        let error = fixture
            .compute(
                json!({"id": "uuid-1"}),
                &[
                    json!({"fullName": {"firstName": "AscNullsLast"}}),
                    json!({"id": "AscNullsFirst"}),
                ],
                true,
            )
            .unwrap_err();
        assert_eq!(
            error.message(),
            "Cursor is missing the value for orderBy field \"fullName.firstName\": it was encoded for a different orderBy. Restart pagination without a cursor."
        );
    }

    #[test]
    fn spec_accepts_a_null_cursor_value_as_covering() {
        let fixture = fixture();
        assert!(fixture
            .compute(
                json!({"closeDate": null, "id": "uuid-1"}),
                &[
                    json!({"closeDate": "AscNullsLast"}),
                    json!({"id": "AscNullsFirst"}),
                ],
                true,
            )
            .is_ok());
    }

    // 'relation orderBy cursor continuation': 3 its.
    #[test]
    fn spec_continues_on_the_joined_column() {
        let fixture = fixture();
        let order_by = [
            json!({"company": {"name": "AscNullsLast"}}),
            json!({"id": "AscNullsFirst"}),
        ];
        let result = fixture
            .compute(
                json!({"company": {"name": "Acme"}, "id": "uuid-1"}),
                &order_by,
                true,
            )
            .unwrap();
        assert_eq!(
            result,
            vec![
                json!({"or": [
                    {"company": {"name": {"gtStrict": "Acme"}}},
                    {"company": {"name": {"isStrictly": "NULL"}}}
                ]}),
                json!({"and": [
                    {"company": {"name": {"eqStrict": "Acme"}}},
                    {"id": {"gtStrict": "uuid-1"}}
                ]}),
            ]
        );
    }

    #[test]
    fn spec_rides_tie_breaking_keys_inside_the_missing_relation_block() {
        let fixture = fixture();
        let order_by = [
            json!({"company": {"name": "AscNullsLast"}}),
            json!({"id": "AscNullsFirst"}),
        ];
        let result = fixture
            .compute(
                json!({"company": {"name": null}, "id": "uuid-1"}),
                &order_by,
                true,
            )
            .unwrap();
        assert_eq!(
            result,
            vec![json!({"and": [
                {"company": {"name": {"isStrictly": "NULL"}}},
                {"id": {"gtStrict": "uuid-1"}}
            ]})]
        );
    }

    #[test]
    fn spec_rejects_a_cursor_without_the_relation_value() {
        let fixture = fixture();
        let order_by = [
            json!({"company": {"name": "AscNullsLast"}}),
            json!({"id": "AscNullsFirst"}),
        ];
        let error = fixture
            .compute(json!({"id": "uuid-1"}), &order_by, true)
            .unwrap_err();
        assert!(error
            .message()
            .contains("Cursor is missing the value for orderBy field \"company.name\""));
    }

    // 'relation orderBy on a composite target field': 2 its.
    #[test]
    fn spec_continues_across_both_composite_properties_of_the_joined_record() {
        let fixture = fixture();
        let order_by = [
            json!({"company": {"contactName": {"firstName": "AscNullsLast"}}}),
            json!({"company": {"contactName": {"lastName": "AscNullsLast"}}}),
            json!({"id": "AscNullsFirst"}),
        ];
        let result = fixture
            .compute(
                json!({"company": {"contactName": {"firstName": "Ada", "lastName": "Lovelace"}}, "id": "uuid-1"}),
                &order_by,
                true,
            )
            .unwrap();
        assert_eq!(
            result,
            vec![
                json!({"or": [
                    {"company": {"contactName": {"firstName": {"gtStrict": "Ada"}}}},
                    {"company": {"contactName": {"firstName": {"isStrictly": "NULL"}}}}
                ]}),
                json!({"and": [
                    {"company": {"contactName": {"firstName": {"eqStrict": "Ada"}}}},
                    {"or": [
                        {"company": {"contactName": {"lastName": {"gtStrict": "Lovelace"}}}},
                        {"company": {"contactName": {"lastName": {"isStrictly": "NULL"}}}}
                    ]}
                ]}),
                json!({"and": [
                    {"company": {"contactName": {"firstName": {"eqStrict": "Ada"}}}},
                    {"company": {"contactName": {"lastName": {"eqStrict": "Lovelace"}}}},
                    {"id": {"gtStrict": "uuid-1"}}
                ]}),
            ]
        );
    }

    #[test]
    fn spec_rejects_a_cursor_missing_one_composite_property_of_the_relation() {
        let fixture = fixture();
        let order_by = [
            json!({"company": {"contactName": {"firstName": "AscNullsLast"}}}),
            json!({"company": {"contactName": {"lastName": "AscNullsLast"}}}),
            json!({"id": "AscNullsFirst"}),
        ];
        let error = fixture
            .compute(
                json!({"company": {"contactName": {"firstName": "Ada"}}, "id": "uuid-1"}),
                &order_by,
                true,
            )
            .unwrap_err();
        assert!(error.message().contains(
            "Cursor is missing the value for orderBy field \"company.contactName.lastName\""
        ));
    }

    // ---- golden replay (eck/contract/js-golden/compute-cursor-arg-filter.json)

    #[test]
    fn golden_compute_cursor_arg_filter() {
        use crate::golden::{self, clean, clean_required, Outcome};
        use crate::golden_fixtures::Fixture;
        use crate::resolve_order_by_leaves::ResolveOrderByContext;

        let golden = golden::load(include_str!(
            "../../../contract/js-golden/compute-cursor-arg-filter.json"
        ));
        let stats = golden::replay("compute-cursor-arg-filter", &golden, |row| {
            let fixture = Fixture::of(&golden.fixtures, row.fixture.as_deref());
            let Some(object) = fixture.objects.get(&fixture.root) else {
                return Outcome::Unsupported("root object".into());
            };
            let context = ResolveOrderByContext {
                object,
                field_by_id: &fixture.fields,
                object_by_id: Some(&fixture.objects),
                assert_field_is_readable: None,
            };
            let cursor = match clean_required(&row.input["cursor"]) {
                Ok(Value::Object(map)) => map,
                Ok(_) => return Outcome::Unsupported("cursor is not an object".into()),
                Err(why) => return Outcome::Unsupported(why),
            };
            let order_by = match clean(&row.input["orderBy"]) {
                Ok(value) => value
                    .and_then(|v| v.as_array().cloned())
                    .unwrap_or_default(),
                Err(why) => return Outcome::Unsupported(why),
            };
            let forward = row.input["isForwardPagination"].as_bool().unwrap_or(false);
            match compute_cursor_arg_filter(&cursor, &order_by, &context, forward) {
                Ok(filter) => Outcome::Output(Value::Array(filter)),
                Err(error) => Outcome::Throws {
                    message: error.message().to_string(),
                    code: error.code().map(String::from),
                    user_friendly_message: error.user_friendly_message().map(String::from),
                },
            }
        });
        assert_eq!(stats.replayed, 911);
    }
}
