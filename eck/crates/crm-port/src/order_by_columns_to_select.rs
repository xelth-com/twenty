//! Q-017 `order_by_columns_to_select`: the columns a query must select so
//! cursors can be built from the records, and the selected-fields tree to
//! readable columns.
//!
//! Ports, file by file:
//!
//! - `packages/twenty-server/src/engine/api/utils/compute-order-by-leaf-column.util.ts`
//!   -> [`compute_order_by_leaf_column`]
//! - `packages/twenty-server/src/engine/api/graphql/graphql-query-runner/utils/build-order-by-columns-to-select.ts`
//!   -> [`build_order_by_columns_to_select`]
//! - `.../utils/build-columns-to-select.ts` -> [`build_columns_to_select`]
//!
//! Column names are Postgres-flat (`nameFirstName`): composite sub-columns
//! via `computeCompositeColumnName` (reusing `crm-core`'s
//! `composite_column_name` — `pascalCase` of an already-camelCase sub-field
//! name is its first letter uppercased), join columns as `<name>Id`. Our
//! store keeps composites nested; the flat names are reproduced as written
//! because cursors and hidden column selection both derive from them.

use crate::port_metadata::RelationType;
use crate::resolve_order_by_leaves::{
    check_if_leaf_can_carry_cursor_value, resolve_order_by_leaves, OrderByLeaf, OrderByLeafKind,
    ResolveOrderByContext,
};
use crate::shared_basics::is_defined;
use crm_core::metadata::{composite_column_name, join_column_name, FieldType};
use serde_json::{Map, Value};

/// `OrderByLeafColumn`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OrderByLeafColumn {
    pub table_alias: String,
    pub column_name: String,
    pub column_type: FieldType,
}

/// `computeOrderByLeafColumn`: ORDER BY, hidden column selection and the
/// cursor raw-row alias all derive from this so they cannot drift apart.
pub fn compute_order_by_leaf_column(
    leaf: &OrderByLeaf<'_>,
    object_name_singular: &str,
) -> Option<OrderByLeafColumn> {
    match &leaf.kind {
        OrderByLeafKind::Relation {
            target_field_metadata,
            target_composite_property,
        } => {
            let target_field_metadata = (*target_field_metadata)?;
            let column_name = match target_composite_property {
                Some(property) => composite_column_name(&leaf.path[1], property.name),
                None => leaf.path[1].clone(),
            };
            let column_type = target_composite_property
                .map(|property| property.field_type.clone())
                .unwrap_or_else(|| target_field_metadata.field_type.clone());
            Some(OrderByLeafColumn {
                table_alias: leaf.path[0].clone(),
                column_name,
                column_type,
            })
        }
        OrderByLeafKind::Composite { composite_property } => Some(OrderByLeafColumn {
            table_alias: object_name_singular.to_string(),
            column_name: composite_column_name(&leaf.path[0], composite_property.name),
            column_type: composite_property.field_type.clone(),
        }),
        OrderByLeafKind::Scalar => Some(OrderByLeafColumn {
            table_alias: object_name_singular.to_string(),
            column_name: leaf.path[0].clone(),
            column_type: leaf.field_metadata.field_type.clone(),
        }),
    }
}

fn columns_object(columns: impl IntoIterator<Item = String>) -> Map<String, Value> {
    let mut map = Map::new();
    for column in columns {
        map.insert(column, Value::Bool(true));
    }
    map
}

/// `buildOrderByColumnsToSelect`: cursors read orderBy values from the
/// record, so every cursor-carrying non-relation leaf's column must be
/// selected (an unselected one degrades to an id-only cursor that skips
/// records, upstream #24333). Relation values are read from the ordering
/// join's raw rows, not a root column.
pub fn build_order_by_columns_to_select(
    order_by: Option<&[Value]>,
    context: &ResolveOrderByContext<'_>,
) -> Result<Map<String, Value>, crate::port_errors::PortError> {
    let mut columns: Vec<String> = Vec::new();

    for leaf in resolve_order_by_leaves(order_by, context, false)?
        .iter()
        .filter(|leaf| check_if_leaf_can_carry_cursor_value(leaf))
    {
        if matches!(leaf.kind, OrderByLeafKind::Relation { .. }) {
            continue;
        }

        if let Some(leaf_column) = compute_order_by_leaf_column(leaf, &context.object.name_singular)
        {
            if !columns.contains(&leaf_column.column_name) {
                columns.push(leaf_column.column_name);
            }
        }
    }

    Ok(columns_object(columns))
}

/// `getRequiredRelationColumns` of `build-columns-to-select.ts`: the join
/// column of every selected MANY_TO_ONE relation (and of a MANY_TO_ONE
/// morph relation whose target object exists). A field id without metadata
/// would throw upstream's `FlatEntityMapsException`; it is skipped here
/// (the fixtures never miss).
fn get_required_relation_columns(
    relations: &Map<String, Value>,
    context: &ResolveOrderByContext<'_>,
) -> Vec<String> {
    let mut required_columns: Vec<String> = Vec::new();

    for field_id in &context.object.field_ids {
        let Some(field_metadata) = context.field_by_id.get(field_id) else {
            continue;
        };

        // `!isDefined(relationValue)` (build-columns-to-select.ts:67 and :97):
        // `isDefined` is false for `undefined` AND for `null`
        // (twenty-shared isDefined.ts:3-5), so a null relation value is not
        // selected
        let relation_value = relations.get(field_metadata.name.as_str());
        let relation_value_defined = is_defined(relation_value);

        if field_metadata.field_type == FieldType::Relation {
            if !relation_value_defined
                || field_metadata.settings.relation_type != Some(RelationType::ManyToOne)
            {
                continue;
            }
            required_columns.push(join_column_name(&field_metadata.name));
        }

        if field_metadata.field_type == FieldType::MorphRelation {
            let target_object_metadata = context.object_by_id.and_then(|objects| {
                field_metadata
                    .relation_target_object_metadata_id
                    .as_deref()
                    .and_then(|id| objects.get(id))
            });

            if field_metadata.settings.relation_type != Some(RelationType::ManyToOne)
                || target_object_metadata.is_none()
            {
                continue;
            }

            if !relation_value_defined {
                continue;
            }

            required_columns.push(join_column_name(&field_metadata.name));
        }
    }

    required_columns
}

/// `buildColumnsToSelect`: the true leaves of the selected-fields tree,
/// plus the join column of every selected many-to-one relation, plus `id`
/// (last, as upstream's object spread places it).
pub fn build_columns_to_select(
    select: &Map<String, Value>,
    relations: &Map<String, Value>,
    context: &ResolveOrderByContext<'_>,
) -> Map<String, Value> {
    let required_relation_columns = get_required_relation_columns(relations, context);

    let mut fields_to_select: Vec<String> = select
        .iter()
        .filter(|(_, value)| **value == Value::Bool(true))
        .map(|(column_name, _)| column_name.clone())
        .collect();

    for column_name in required_relation_columns {
        if !fields_to_select.contains(&column_name) {
            fields_to_select.push(column_name);
        }
    }

    // `{ ...fieldsToSelect, id: true }` — id last, overwriting nothing.
    let mut result = columns_object(fields_to_select);
    result.insert("id".to_string(), Value::Bool(true));

    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::port_metadata::{PortFieldMetadata, PortFieldSettings, PortObjectMetadata};
    use serde_json::json;
    use std::collections::HashMap;

    fn field(
        id: &str,
        name: &str,
        field_type: FieldType,
        relation: Option<RelationType>,
    ) -> PortFieldMetadata {
        PortFieldMetadata {
            id: id.to_string(),
            universal_identifier: id.to_string(),
            name: name.to_string(),
            object_metadata_id: "obj-id".to_string(),
            field_type,
            is_nullable: true,
            relation_target_object_metadata_id: None,
            morph_id: None,
            settings: PortFieldSettings {
                relation_type: relation,
            },
        }
    }

    // build-order-by-columns-to-select.spec.ts: the 6 its.
    struct OrderFixture {
        field_by_id: HashMap<String, PortFieldMetadata>,
        root_object: PortObjectMetadata,
    }

    fn order_fixture() -> OrderFixture {
        let mut field_by_id = HashMap::new();
        for field in [
            field("closedate-id", "closeDate", FieldType::DateTime, None),
            field("fullname-id", "name", FieldType::FullName, None),
            field(
                "company-id",
                "company",
                FieldType::Relation,
                Some(RelationType::ManyToOne),
            ),
            field(
                "owner-id",
                "owner",
                FieldType::MorphRelation,
                Some(RelationType::ManyToOne),
            ),
        ] {
            field_by_id.insert(field.id.clone(), field);
        }
        OrderFixture {
            field_by_id,
            root_object: PortObjectMetadata {
                id: "obj-id".to_string(),
                name_singular: "opportunity".to_string(),
                field_ids: vec![
                    "closedate-id".into(),
                    "fullname-id".into(),
                    "company-id".into(),
                    "owner-id".into(),
                ],
            },
        }
    }

    impl OrderFixture {
        fn build(&self, order_by: Option<&[Value]>) -> Map<String, Value> {
            let context = ResolveOrderByContext {
                object: &self.root_object,
                field_by_id: &self.field_by_id,
                object_by_id: None,
                assert_field_is_readable: None,
            };
            build_order_by_columns_to_select(order_by, &context).unwrap()
        }
    }

    #[test]
    fn spec_selects_a_scalar_order_by_column() {
        let fixture = order_fixture();
        assert_eq!(
            fixture.build(Some(&[json!({"closeDate": "AscNullsLast"})])),
            columns_object(vec!["closeDate".to_string()])
        );
    }

    #[test]
    fn spec_expands_composite_order_by_fields_to_flat_sub_field_columns() {
        let fixture = order_fixture();
        assert_eq!(
            fixture.build(Some(&[
                json!({"name": {"firstName": "AscNullsLast", "lastName": "DescNullsLast"}})
            ])),
            columns_object(vec![
                "nameFirstName".to_string(),
                "nameLastName".to_string()
            ])
        );
    }

    #[test]
    fn spec_skips_relation_order_by_fields() {
        let fixture = order_fixture();
        assert_eq!(
            fixture.build(Some(&[
                json!({"company": {"name": "AscNullsLast"}}),
                json!({"closeDate": "AscNullsLast"})
            ])),
            columns_object(vec!["closeDate".to_string()])
        );
    }

    #[test]
    fn spec_skips_morph_relation_order_by_fields() {
        let fixture = order_fixture();
        assert_eq!(
            fixture.build(Some(&[
                json!({"owner": {"name": "AscNullsLast"}}),
                json!({"closeDate": "AscNullsLast"})
            ])),
            columns_object(vec!["closeDate".to_string()])
        );
    }

    #[test]
    fn spec_selects_the_join_column_when_ordering_by_the_foreign_key() {
        let fixture = order_fixture();
        assert_eq!(
            fixture.build(Some(&[json!({"companyId": "AscNullsLast"})])),
            columns_object(vec!["companyId".to_string()])
        );
    }

    #[test]
    fn spec_skips_unknown_fields_and_handles_undefined_order_by() {
        let fixture = order_fixture();
        assert_eq!(
            fixture.build(Some(&[json!({"unknownField": "AscNullsLast"})])),
            columns_object(Vec::new())
        );
        assert_eq!(fixture.build(None), columns_object(Vec::new()));
    }

    // build-columns-to-select.spec.ts: the 5 its.
    struct ColumnsFixture {
        field_by_id: HashMap<String, PortFieldMetadata>,
        object_by_id: HashMap<String, PortObjectMetadata>,
        root_object: PortObjectMetadata,
    }

    fn columns_fixture(relation_type: RelationType) -> ColumnsFixture {
        let name_field = field("name-field-id", "name", FieldType::FullName, None);
        let mut company_field = field(
            "company-field-id",
            "company",
            FieldType::Relation,
            Some(relation_type),
        );
        company_field.relation_target_object_metadata_id = Some("company-object-id".to_string());

        let mut field_by_id = HashMap::new();
        field_by_id.insert(name_field.id.clone(), name_field);
        field_by_id.insert(company_field.id.clone(), company_field);

        let root_object = PortObjectMetadata {
            id: "person-object-id".to_string(),
            name_singular: "person".to_string(),
            field_ids: vec!["name-field-id".to_string(), "company-field-id".to_string()],
        };
        let company_object = PortObjectMetadata {
            id: "company-object-id".to_string(),
            name_singular: "company".to_string(),
            field_ids: vec![],
        };
        let object_by_id = HashMap::from([
            ("person-object-id".to_string(), root_object.clone()),
            ("company-object-id".to_string(), company_object),
        ]);

        ColumnsFixture {
            field_by_id,
            object_by_id,
            root_object,
        }
    }

    impl ColumnsFixture {
        fn build(&self, select: Value, relations: Value) -> Map<String, Value> {
            let context = ResolveOrderByContext {
                object: &self.root_object,
                field_by_id: &self.field_by_id,
                object_by_id: Some(&self.object_by_id),
                assert_field_is_readable: None,
            };
            build_columns_to_select(
                select.as_object().unwrap(),
                relations.as_object().unwrap(),
                &context,
            )
        }
    }

    #[test]
    fn spec_builds_columns_to_select_with_relation_fields() {
        let fixture = columns_fixture(RelationType::ManyToOne);
        assert_eq!(
            fixture.build(
                json!({"nameFirstName": true, "company": {"id": true, "name": true}}),
                json!({"company": {}})
            ),
            columns_object(vec![
                "nameFirstName".to_string(),
                "companyId".to_string(),
                "id".to_string()
            ])
        );
    }

    #[test]
    fn spec_builds_columns_to_select_without_relation_fields() {
        let fixture = columns_fixture(RelationType::ManyToOne);
        assert_eq!(
            fixture.build(
                json!({"nameFirstName": true, "nameLastName": true}),
                json!({})
            ),
            columns_object(vec![
                "nameFirstName".to_string(),
                "nameLastName".to_string(),
                "id".to_string()
            ])
        );
    }

    #[test]
    fn spec_filters_out_non_boolean_values_from_select() {
        let fixture = columns_fixture(RelationType::ManyToOne);
        assert_eq!(
            fixture.build(
                json!({"nameFirstName": true, "nameLastName": false, "company": {"id": true}}),
                json!({})
            ),
            columns_object(vec!["nameFirstName".to_string(), "id".to_string()])
        );
    }

    #[test]
    fn spec_handles_a_relations_entry_for_a_non_relation_field() {
        let fixture = columns_fixture(RelationType::ManyToOne);
        assert_eq!(
            fixture.build(json!({"nameFirstName": true}), json!({"name": {}})),
            columns_object(vec!["nameFirstName".to_string(), "id".to_string()])
        );
    }

    #[test]
    fn spec_handles_a_relation_that_is_not_many_to_one() {
        let fixture = columns_fixture(RelationType::OneToMany);
        assert_eq!(
            fixture.build(json!({"nameFirstName": true}), json!({"company": {}})),
            columns_object(vec!["nameFirstName".to_string(), "id".to_string()])
        );
    }

    // computeOrderByLeafColumn has no spec of its own: its three arms,
    // including the relation column derivation.
    #[test]
    fn leaf_column_derivation() {
        let fixture = columns_fixture(RelationType::ManyToOne);
        let context = ResolveOrderByContext {
            object: &fixture.root_object,
            field_by_id: &fixture.field_by_id,
            object_by_id: Some(&fixture.object_by_id),
            assert_field_is_readable: None,
        };

        // Scalar.
        let leaves = resolve_order_by_leaves(
            Some(&[json!({"name": {"firstName": "AscNullsLast"}})]),
            &context,
            false,
        )
        .unwrap();
        assert_eq!(
            compute_order_by_leaf_column(&leaves[0], "person"),
            Some(OrderByLeafColumn {
                table_alias: "person".to_string(),
                column_name: "nameFirstName".to_string(),
                column_type: FieldType::Text,
            })
        );

        // A resolved relation leaf: the column lives on the join alias.
        let mut company_name = field("company-name-id", "name", FieldType::Text, None);
        company_name.object_metadata_id = "company-object-id".to_string();
        let mut field_by_id = fixture.field_by_id.clone();
        field_by_id.insert(company_name.id.clone(), company_name);
        let mut company_object = fixture
            .object_by_id
            .get("company-object-id")
            .cloned()
            .unwrap();
        company_object.field_ids = vec!["company-name-id".to_string()];
        let mut object_by_id = fixture.object_by_id.clone();
        object_by_id.insert(company_object.id.clone(), company_object);

        let context = ResolveOrderByContext {
            object: &fixture.root_object,
            field_by_id: &field_by_id,
            object_by_id: Some(&object_by_id),
            assert_field_is_readable: None,
        };
        let leaves = resolve_order_by_leaves(
            Some(&[json!({"company": {"name": "AscNullsLast"}})]),
            &context,
            false,
        )
        .unwrap();
        assert_eq!(
            compute_order_by_leaf_column(&leaves[0], "person"),
            Some(OrderByLeafColumn {
                table_alias: "company".to_string(),
                column_name: "name".to_string(),
                column_type: FieldType::Text,
            })
        );

        // An UNRESOLVED relation leaf (no object maps) gives no column.
        let context_without_maps = ResolveOrderByContext {
            object: &fixture.root_object,
            field_by_id: &fixture.field_by_id,
            object_by_id: None,
            assert_field_is_readable: None,
        };
        let leaves = resolve_order_by_leaves(
            Some(&[json!({"company": {"name": "AscNullsLast"}})]),
            &context_without_maps,
            false,
        )
        .unwrap();
        assert_eq!(compute_order_by_leaf_column(&leaves[0], "person"), None);
    }

    // ---- golden replay (eck/contract/js-golden/order-by-columns-to-select.json)

    #[test]
    fn golden_order_by_columns_to_select() {
        use crate::golden::{self, clean, clean_required, Outcome};
        use crate::golden_fixtures::Fixture;

        let golden = golden::load(include_str!(
            "../../../contract/js-golden/order-by-columns-to-select.json"
        ));
        let stats = golden::replay("order-by-columns-to-select", &golden, |row| {
            let fixture = Fixture::of(&golden.fixtures, row.fixture.as_deref());
            let Some(object) = fixture.objects.get(&fixture.root) else {
                return Outcome::Unsupported("root object".into());
            };
            match row.function.as_deref() {
                Some("buildOrderByColumnsToSelect") => {
                    let context = ResolveOrderByContext {
                        object,
                        field_by_id: &fixture.fields,
                        object_by_id: None,
                        assert_field_is_readable: None,
                    };
                    let order_by = match clean(&row.input["orderBy"]) {
                        Ok(value) => value.and_then(|v| v.as_array().cloned()),
                        Err(why) => return Outcome::Unsupported(why),
                    };
                    match build_order_by_columns_to_select(order_by.as_deref(), &context) {
                        Ok(columns) => Outcome::Output(Value::Object(columns)),
                        Err(error) => Outcome::Throws {
                            message: error.message().to_string(),
                            code: error.code().map(String::from),
                            user_friendly_message: error.user_friendly_message().map(String::from),
                        },
                    }
                }
                Some("buildColumnsToSelect") => {
                    let context = ResolveOrderByContext {
                        object,
                        field_by_id: &fixture.fields,
                        object_by_id: Some(&fixture.objects),
                        assert_field_is_readable: None,
                    };
                    let (select, relations) = match (
                        clean_required(&row.input["select"]),
                        clean_required(&row.input["relations"]),
                    ) {
                        (Ok(Value::Object(select)), Ok(Value::Object(relations))) => {
                            (select, relations)
                        }
                        (Err(why), _) | (_, Err(why)) => return Outcome::Unsupported(why),
                        _ => {
                            return Outcome::Unsupported(
                                "select / relations are not objects".into(),
                            )
                        }
                    };
                    Outcome::Output(Value::Object(build_columns_to_select(
                        &select, &relations, &context,
                    )))
                }
                other => Outcome::Unsupported(format!("function {other:?}")),
            }
        });
        assert_eq!(stats.replayed, 1397);
    }
}
