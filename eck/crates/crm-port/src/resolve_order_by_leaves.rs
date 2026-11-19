//! Q-015 `resolve_order_by_leaves`: one walk over an `orderBy` list,
//! shared by SQL ordering, column selection, cursors and keyset conditions
//! so they cannot drift apart.
//!
//! Ports `packages/twenty-server/src/engine/api/utils/resolve-order-by-leaves.utils.ts`
//! (with `is-composite-field-metadata-type.util.ts`,
//! `is-morph-or-relation-flat-field-metadata.util.ts` /
//! `isMorphRelationHead` and
//! `build-field-maps-from-flat-object-metadata.util.ts` folded into
//! [`crate::port_metadata`]).
//!
//! `assertFieldIsReadableOrThrow` is upstream's permission boundary
//! (ARCHITECTURE section 4 keeps it with the supervisor) and is NOT
//! ported: [`ResolveOrderByContext::assert_field_is_readable`] is an
//! optional hook with the same shape — permission hook not ported.

use crate::composite_type_definitions::{composite_type_definition, CompositeProperty};
use crate::port_errors::{
    GraphqlQueryRunnerException, GraphqlQueryRunnerExceptionCode, PortError, STANDARD_ERROR_MESSAGE,
};
use crate::port_metadata::{
    build_field_maps_from_object_metadata, PortFieldMetadata, PortObjectMetadata,
};
use crate::query_constants::OrderByDirection;
use crate::shared_basics::is_plain_object;
use serde_json::{Map, Value};
use std::collections::{HashMap, HashSet};

/// One resolved order-by leaf.
#[derive(Debug, Clone, PartialEq)]
pub struct OrderByLeaf<'a> {
    /// Both the cursor value path and the keyset filter nesting, e.g.
    /// `["company", "name", "firstName"]`.
    pub path: Vec<String>,
    pub direction: OrderByDirection,
    pub field_metadata: &'a PortFieldMetadata,
    pub kind: OrderByLeafKind<'a>,
}

/// The kind of an [`OrderByLeaf`].
#[derive(Debug, Clone, PartialEq)]
pub enum OrderByLeafKind<'a> {
    /// Scalar columns, including join columns addressed directly
    /// (`companyId`).
    Scalar,
    Composite {
        composite_property: &'a CompositeProperty,
    },
    Relation {
        /// Only resolved when the object maps are provided; the keyset
        /// condition builder needs them for NULL semantics.
        target_field_metadata: Option<&'a PortFieldMetadata>,
        target_composite_property: Option<&'a CompositeProperty>,
    },
}

/// The permission hook: `assertFieldIsReadableOrThrow`, NOT ported
/// (permission hook; ARCHITECTURE section 4 keeps it with the supervisor).
pub type AssertFieldIsReadable<'a> =
    Option<&'a dyn Fn(&PortObjectMetadata, &PortFieldMetadata) -> Result<(), PortError>>;

/// The metadata a resolution walks.
pub struct ResolveOrderByContext<'a> {
    pub object: &'a PortObjectMetadata,
    /// Every field of every object involved, by id.
    pub field_by_id: &'a HashMap<String, PortFieldMetadata>,
    /// Object metadata by id; without it relation leaves stay unresolved
    /// (enough for consumers ignoring them).
    pub object_by_id: Option<&'a HashMap<String, PortObjectMetadata>>,
    /// The permission boundary: [`AssertFieldIsReadable`].
    pub assert_field_is_readable: AssertFieldIsReadable<'a>,
}

fn throw_invalid_order_by_input(message: impl Into<String>) -> PortError {
    PortError::GraphqlQueryRunner(GraphqlQueryRunnerException::new(
        message,
        GraphqlQueryRunnerExceptionCode::InvalidQueryInput,
        STANDARD_ERROR_MESSAGE,
    ))
}

fn field_not_found(message: impl Into<String>) -> PortError {
    PortError::GraphqlQueryRunner(GraphqlQueryRunnerException::new(
        message,
        GraphqlQueryRunnerExceptionCode::FieldNotFound,
        STANDARD_ERROR_MESSAGE,
    ))
}

/// `flattenNestedOrderByValue`.
fn flatten_nested_order_by_value(value: &Value) -> Vec<(Vec<String>, OrderByDirection)> {
    let Some(entries) = value.as_object() else {
        return Vec::new();
    };

    let mut flattened = Vec::new();
    for (key, nested_value) in entries {
        if is_plain_object(Some(nested_value)) {
            for (mut path, direction) in flatten_nested_order_by_value(nested_value) {
                path.insert(0, key.clone());
                flattened.push((path, direction));
            }
        } else if let Some(direction) = nested_value.as_str().and_then(OrderByDirection::from_code)
        {
            flattened.push((vec![key.clone()], direction));
        }
    }
    flattened
}

type RelationLeafResult<'a> = Result<Option<OrderByLeaf<'a>>, PortError>;

/// `resolveRelationLeaf`.
fn resolve_relation_leaf<'a>(
    field_metadata: &'a PortFieldMetadata,
    path: Vec<String>,
    direction: OrderByDirection,
    context: &ResolveOrderByContext<'a>,
    strict_validation: bool,
) -> RelationLeafResult<'a> {
    let target_object_metadata = context.object_by_id.and_then(|objects| {
        field_metadata
            .relation_target_object_metadata_id
            .as_deref()
            .and_then(|id| objects.get(id))
    });

    let Some(target_object_metadata) = target_object_metadata else {
        return Ok(Some(OrderByLeaf {
            path,
            direction,
            field_metadata,
            kind: OrderByLeafKind::Relation {
                target_field_metadata: None,
                target_composite_property: None,
            },
        }));
    };

    // const [, targetFieldName, targetPropertyName, ...extraPath] = path;
    let target_field_name = path.get(1).cloned().unwrap_or_default();
    let target_property_name = path.get(2).cloned();
    let extra_path_len = path.len().saturating_sub(3);

    let target_field_id =
        build_field_maps_from_object_metadata(context.field_by_id, target_object_metadata)
            .field_id_by_name
            .get(&target_field_name)
            .cloned();
    let target_field_metadata = target_field_id
        .as_deref()
        .and_then(|id| context.field_by_id.get(id));

    let Some(target_field_metadata) = target_field_metadata else {
        if strict_validation {
            return Err(field_not_found(format!(
                "Nested field \"{target_field_name}\" not found in target object \"{}\"",
                target_object_metadata.name_singular
            )));
        }
        return Ok(None);
    };

    if let Some(assert) = context.assert_field_is_readable {
        assert(target_object_metadata, target_field_metadata)?;
    }

    if target_field_metadata.is_composite() {
        let target_composite_property =
            composite_type_definition(&target_field_metadata.field_type).and_then(|definition| {
                definition
                    .properties
                    .iter()
                    .find(|property| Some(property.name) == target_property_name.as_deref())
            });

        if target_composite_property.is_none() || extra_path_len > 0 {
            if strict_validation {
                return Err(throw_invalid_order_by_input(format!(
                    "Composite field \"{}.{target_field_name}\" requires one of its sub fields to be ordered",
                    path[0]
                )));
            }
            return Ok(None);
        }

        return Ok(Some(OrderByLeaf {
            path,
            direction,
            field_metadata,
            kind: OrderByLeafKind::Relation {
                target_field_metadata: Some(target_field_metadata),
                target_composite_property,
            },
        }));
    }

    if target_property_name.is_some() {
        if strict_validation {
            return Err(throw_invalid_order_by_input(format!(
                "Field \"{}.{target_field_name}\" does not support nested ordering",
                path[0]
            )));
        }
        return Ok(None);
    }

    Ok(Some(OrderByLeaf {
        path,
        direction,
        field_metadata,
        kind: OrderByLeafKind::Relation {
            target_field_metadata: Some(target_field_metadata),
            target_composite_property: None,
        },
    }))
}

/// `resolveOrderByLeaves`. Duplicates keep their first occurrence (a
/// caller-provided id ordering wins over the appended tie-breaker); strict
/// mode raises, lenient mode skips bad entries.
pub fn resolve_order_by_leaves<'a>(
    order_by: Option<&[Value]>,
    context: &ResolveOrderByContext<'a>,
    strict_validation: bool,
) -> Result<Vec<OrderByLeaf<'a>>, PortError> {
    let Some(order_by) = order_by else {
        return Ok(Vec::new());
    };
    if order_by.is_empty() {
        return Ok(Vec::new());
    }

    let maps = build_field_maps_from_object_metadata(context.field_by_id, context.object);

    let mut leaves: Vec<OrderByLeaf> = Vec::new();
    let mut seen_paths: HashSet<String> = HashSet::new();

    fn push_leaf<'a>(
        leaves: &mut Vec<OrderByLeaf<'a>>,
        seen_paths: &mut HashSet<String>,
        leaf: OrderByLeaf<'a>,
    ) {
        let path_key = leaf.path.join(".");
        if seen_paths.contains(&path_key) {
            return;
        }
        seen_paths.insert(path_key);
        leaves.push(leaf);
    }

    for order_by_entry in order_by {
        let Some(entries) = order_by_entry.as_object() else {
            continue;
        };
        for (field_name, order_by_value) in entries {
            // resolveFilterKeyFieldMetadata: name first, then join column.
            let is_referenced_by_field_name = maps.field_id_by_name.contains_key(field_name);
            let field_id = maps
                .field_id_by_name
                .get(field_name)
                .or_else(|| maps.field_id_by_join_column_name.get(field_name));
            let field_metadata = field_id.and_then(|id| context.field_by_id.get(id));

            let Some(field_metadata) = field_metadata else {
                if strict_validation {
                    return Err(field_not_found(format!(
                        "Field \"{field_name}\" does not exist or is not sortable"
                    )));
                }
                continue;
            };

            if let Some(assert) = context.assert_field_is_readable {
                assert(context.object, field_metadata)?;
            }

            if is_referenced_by_field_name && field_metadata.is_morph_or_relation() {
                if !is_plain_object(Some(order_by_value)) {
                    if strict_validation {
                        return Err(throw_invalid_order_by_input(format!(
                            "Relation field \"{field_name}\" requires nested field ordering (e.g., {{ {field_name}: {{ fieldName: 'AscNullsFirst' }} }})"
                        )));
                    }
                    continue;
                }

                let flattened_relation_paths = flatten_nested_order_by_value(order_by_value);

                if flattened_relation_paths.is_empty() && strict_validation {
                    return Err(throw_invalid_order_by_input(format!(
                        "Relation field \"{field_name}\" requires nested field ordering (e.g., {{ {field_name}: {{ fieldName: 'AscNullsFirst' }} }})"
                    )));
                }

                for (path, direction) in flattened_relation_paths {
                    let mut full_path = vec![field_name.clone()];
                    full_path.extend(path);
                    if let Some(relation_leaf) = resolve_relation_leaf(
                        field_metadata,
                        full_path,
                        direction,
                        context,
                        strict_validation,
                    )? {
                        push_leaf(&mut leaves, &mut seen_paths, relation_leaf);
                    }
                }
                continue;
            }

            if is_referenced_by_field_name && field_metadata.is_composite() {
                if !is_plain_object(Some(order_by_value)) {
                    if strict_validation {
                        return Err(throw_invalid_order_by_input(format!(
                            "Composite field \"{field_name}\" requires subfield ordering (e.g., {{ {field_name}: {{ subFieldName: 'AscNullsFirst' }} }})"
                        )));
                    }
                    continue;
                }

                let composite_type = composite_type_definition(&field_metadata.field_type);

                for (property_name, direction_value) in order_by_value.as_object().expect("checked")
                {
                    let composite_property = composite_type.and_then(|definition| {
                        definition
                            .properties
                            .iter()
                            .find(|property| property.name == property_name)
                    });

                    let Some(composite_property) = composite_property else {
                        if strict_validation {
                            return Err(throw_invalid_order_by_input(format!(
                                "Sub field \"{property_name}\" not found for composite field \"{field_name}\""
                            )));
                        }
                        continue;
                    };

                    let Some(direction) = direction_value
                        .as_str()
                        .and_then(OrderByDirection::from_code)
                    else {
                        if strict_validation {
                            return Err(throw_invalid_order_by_input(format!(
                                "Composite sub field \"{field_name}.{property_name}\" requires a direction value (AscNullsFirst, AscNullsLast, DescNullsFirst, DescNullsLast)"
                            )));
                        }
                        continue;
                    };

                    push_leaf(
                        &mut leaves,
                        &mut seen_paths,
                        OrderByLeaf {
                            path: vec![field_name.clone(), property_name.clone()],
                            direction,
                            field_metadata,
                            kind: OrderByLeafKind::Composite { composite_property },
                        },
                    );
                }
                continue;
            }

            let Some(direction) = order_by_value
                .as_str()
                .and_then(OrderByDirection::from_code)
            else {
                if strict_validation {
                    return Err(throw_invalid_order_by_input(format!(
                        "Scalar field \"{field_name}\" requires a direction value (AscNullsFirst, AscNullsLast, DescNullsFirst, DescNullsLast)"
                    )));
                }
                continue;
            };

            push_leaf(
                &mut leaves,
                &mut seen_paths,
                OrderByLeaf {
                    path: vec![field_name.clone()],
                    direction,
                    field_metadata,
                    kind: OrderByLeafKind::Scalar,
                },
            );
        }
    }

    Ok(leaves)
}

/// `buildOrderByFromLeaves`: rebuild the canonical orderBy from the leaves.
pub fn build_order_by_from_leaves(leaves: &[OrderByLeaf<'_>]) -> Vec<Value> {
    leaves
        .iter()
        .map(|leaf| {
            // path.reduceRight((nested, key) => ({ [key]: nested }), direction)
            let mut nested = Value::String(leaf.direction.as_str().to_string());
            for key in leaf.path.iter().rev() {
                let mut object = Map::new();
                object.insert(key.clone(), nested);
                nested = Value::Object(object);
            }
            nested
        })
        .collect()
}

/// `checkIfLeafCanCarryCursorValue`: RAW_JSON sub-fields sort but take no
/// part in cursors.
pub fn check_if_leaf_can_carry_cursor_value(leaf: &OrderByLeaf<'_>) -> bool {
    use crm_core::metadata::FieldType;
    match &leaf.kind {
        OrderByLeafKind::Relation {
            target_composite_property,
            ..
        } => target_composite_property
            .map(|property| property.field_type != FieldType::RawJson)
            .unwrap_or(true),
        OrderByLeafKind::Composite { composite_property } => {
            composite_property.field_type != FieldType::RawJson
        }
        OrderByLeafKind::Scalar => true,
    }
}

/// `getCursorValueForLeaf`: read the leaf's value out of a decoded cursor,
/// falling back to legacy dotted keys (`"name.firstName"`) for multi-part
/// paths. `None` is upstream's `undefined`.
pub fn get_cursor_value_for_leaf<'a>(
    cursor: &'a Map<String, Value>,
    leaf: &OrderByLeaf<'_>,
) -> Option<&'a Value> {
    let mut current: Option<&Value> = None;
    for key in &leaf.path {
        let next = match current {
            None => cursor.get(key.as_str()),
            Some(value) => value
                .as_object()
                .and_then(|object| object.get(key.as_str())),
        };
        match next {
            Some(next) => current = Some(next),
            None => {
                current = None;
                break;
            }
        }
    }

    match current {
        Some(value) => Some(value),
        // Legacy cursors carried composite values under dotted keys.
        None if leaf.path.len() > 1 => cursor.get(&leaf.path.join(".")),
        None => None,
    }
}

/// A cursor as a plain JSON object for [`get_cursor_value_for_leaf`].
pub fn cursor_object(value: &Value) -> Option<&Map<String, Value>> {
    value.as_object()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::port_metadata::{PortFieldSettings, RelationType};
    use crm_core::metadata::FieldType;
    use serde_json::json;
    use std::collections::HashMap;

    fn field(id: &str, name: &str, field_type: FieldType) -> PortFieldMetadata {
        PortFieldMetadata {
            id: id.to_string(),
            universal_identifier: id.to_string(),
            name: name.to_string(),
            object_metadata_id: "object-id".to_string(),
            field_type,
            is_nullable: true,
            relation_target_object_metadata_id: None,
            morph_id: None,
            settings: PortFieldSettings::default(),
        }
    }

    fn fixture() -> (
        HashMap<String, PortFieldMetadata>,
        HashMap<String, PortObjectMetadata>,
        PortObjectMetadata,
    ) {
        let close_date_field = field("closedate-id", "closeDate", FieldType::DateTime);
        let full_name_field = field("fullname-id", "fullName", FieldType::FullName);
        let links_field = field("links-id", "domainName", FieldType::Links);
        let mut company_field = field("company-id", "company", FieldType::Relation);
        company_field.relation_target_object_metadata_id = Some("company-object-id".to_string());
        company_field.settings.relation_type = Some(RelationType::ManyToOne);

        let mut company_name_field = field("company-name-id", "name", FieldType::Text);
        company_name_field.object_metadata_id = "company-object-id".to_string();
        let mut company_contact_name_field =
            field("company-contactname-id", "contactName", FieldType::FullName);
        company_contact_name_field.object_metadata_id = "company-object-id".to_string();

        let mut field_by_id = HashMap::new();
        for field in [
            field("id-id", "id", FieldType::Uuid),
            close_date_field.clone(),
            full_name_field,
            links_field,
            company_field,
            company_name_field,
            company_contact_name_field,
        ] {
            field_by_id.insert(field.id.clone(), field);
        }

        let root_object = PortObjectMetadata {
            id: "object-id".to_string(),
            name_singular: "opportunity".to_string(),
            field_ids: vec![
                "id-id".to_string(),
                "closedate-id".to_string(),
                "fullname-id".to_string(),
                "links-id".to_string(),
                "company-id".to_string(),
            ],
        };
        let company_object = PortObjectMetadata {
            id: "company-object-id".to_string(),
            name_singular: "company".to_string(),
            field_ids: vec![
                "company-name-id".to_string(),
                "company-contactname-id".to_string(),
            ],
        };
        let object_by_id = HashMap::from([
            ("object-id".to_string(), root_object.clone()),
            ("company-object-id".to_string(), company_object),
        ]);

        (field_by_id, object_by_id, root_object)
    }

    // The borrow-friendly harness the tests use.
    struct Fixture {
        field_by_id: HashMap<String, PortFieldMetadata>,
        object_by_id: HashMap<String, PortObjectMetadata>,
        root_object: PortObjectMetadata,
    }

    impl Fixture {
        fn resolve<'a>(
            &'a self,
            order_by: Option<&[Value]>,
            strict: bool,
            with_object_maps: bool,
            assert_readable: AssertFieldIsReadable<'a>,
        ) -> Result<Vec<OrderByLeaf<'a>>, PortError> {
            let context = ResolveOrderByContext {
                object: &self.root_object,
                field_by_id: &self.field_by_id,
                object_by_id: if with_object_maps {
                    Some(&self.object_by_id)
                } else {
                    None
                },
                assert_field_is_readable: assert_readable,
            };
            resolve_order_by_leaves(order_by, &context, strict)
        }
    }

    fn leaf_shapes<'a>(
        leaves: &'a [OrderByLeaf<'_>],
    ) -> Vec<(Vec<&'a str>, &'static str, &'static str)> {
        leaves
            .iter()
            .map(|leaf| {
                let kind = match leaf.kind {
                    OrderByLeafKind::Scalar => "scalar",
                    OrderByLeafKind::Composite { .. } => "composite",
                    OrderByLeafKind::Relation { .. } => "relation",
                };
                (
                    leaf.path.iter().map(String::as_str).collect::<Vec<_>>(),
                    leaf.direction.as_str(),
                    kind,
                )
            })
            .collect()
    }

    // Spec: flatten scalar, composite and relation entries.
    #[test]
    fn spec_flattens_scalar_composite_and_relation_entries() {
        let (field_by_id, object_by_id, root_object) = fixture();
        let fixture = Fixture {
            field_by_id,
            object_by_id,
            root_object,
        };
        let order_by = vec![
            json!({"closeDate": "DescNullsLast"}),
            json!({"fullName": {"firstName": "AscNullsLast", "lastName": "DescNullsFirst"}}),
            json!({"company": {"name": "AscNullsLast"}}),
            json!({"companyId": "AscNullsFirst"}),
        ];
        let leaves = fixture
            .resolve(Some(&order_by), false, false, None)
            .unwrap();
        assert_eq!(
            leaf_shapes(&leaves),
            vec![
                (vec!["closeDate"], "DescNullsLast", "scalar"),
                (vec!["fullName", "firstName"], "AscNullsLast", "composite"),
                (vec!["fullName", "lastName"], "DescNullsFirst", "composite"),
                (vec!["company", "name"], "AscNullsLast", "relation"),
                (vec!["companyId"], "AscNullsFirst", "scalar"),
            ]
        );
    }

    #[test]
    fn spec_keeps_the_first_occurrence_of_a_duplicate() {
        let (field_by_id, object_by_id, root_object) = fixture();
        let fixture = Fixture {
            field_by_id,
            object_by_id,
            root_object,
        };
        let order_by = vec![
            json!({"closeDate": "AscNullsLast"}),
            json!({"closeDate": "DescNullsFirst"}),
        ];
        let leaves = fixture
            .resolve(Some(&order_by), false, false, None)
            .unwrap();
        assert_eq!(leaves.len(), 1);
        assert_eq!(leaves[0].direction, OrderByDirection::AscNullsLast);
    }

    #[test]
    fn spec_caller_provided_id_ordering_wins() {
        let (field_by_id, object_by_id, root_object) = fixture();
        let fixture = Fixture {
            field_by_id,
            object_by_id,
            root_object,
        };
        let order_by = vec![
            json!({"id": "DescNullsLast"}),
            json!({"id": "AscNullsFirst"}),
        ];
        let leaves = fixture
            .resolve(Some(&order_by), false, false, None)
            .unwrap();
        assert_eq!(leaves.len(), 1);
        assert_eq!(leaves[0].direction, OrderByDirection::DescNullsLast);
    }

    #[test]
    fn spec_rebuilds_the_canonical_order_by() {
        let (field_by_id, object_by_id, root_object) = fixture();
        let fixture = Fixture {
            field_by_id,
            object_by_id,
            root_object,
        };
        let order_by = vec![
            json!({"fullName": {"firstName": "AscNullsLast", "lastName": "AscNullsLast"}}),
            json!({"company": {"name": "DescNullsLast"}}),
            json!({"id": "AscNullsFirst"}),
        ];
        let leaves = fixture
            .resolve(Some(&order_by), false, false, None)
            .unwrap();
        assert_eq!(
            build_order_by_from_leaves(&leaves),
            vec![
                json!({"fullName": {"firstName": "AscNullsLast"}}),
                json!({"fullName": {"lastName": "AscNullsLast"}}),
                json!({"company": {"name": "DescNullsLast"}}),
                json!({"id": "AscNullsFirst"}),
            ]
        );
    }

    #[test]
    fn spec_flattens_a_relation_ordered_by_a_composite_target_field() {
        let (field_by_id, object_by_id, root_object) = fixture();
        let fixture = Fixture {
            field_by_id,
            object_by_id,
            root_object,
        };
        let order_by = vec![
            json!({"company": {"name": {"firstName": "AscNullsLast"}}}),
            json!({"company": {"name": {"lastName": "AscNullsLast"}}}),
        ];
        let leaves = fixture
            .resolve(Some(&order_by), false, false, None)
            .unwrap();
        let paths: Vec<Vec<String>> = leaves.iter().map(|leaf| leaf.path.clone()).collect();
        assert_eq!(
            paths,
            vec![
                vec!["company", "name", "firstName"],
                vec!["company", "name", "lastName"],
            ]
        );
        assert_eq!(
            build_order_by_from_leaves(&leaves),
            vec![
                json!({"company": {"name": {"firstName": "AscNullsLast"}}}),
                json!({"company": {"name": {"lastName": "AscNullsLast"}}}),
            ]
        );
    }

    #[test]
    fn spec_skips_unknown_fields_when_lenient_and_throws_when_strict() {
        let (field_by_id, object_by_id, root_object) = fixture();
        let fixture = Fixture {
            field_by_id,
            object_by_id,
            root_object,
        };
        let order_by = vec![json!({"unknownField": "AscNullsLast"})];
        assert_eq!(
            fixture
                .resolve(Some(&order_by), false, false, None)
                .unwrap()
                .len(),
            0
        );
        let error = fixture
            .resolve(Some(&order_by), true, false, None)
            .unwrap_err();
        assert!(matches!(
            error,
            PortError::GraphqlQueryRunner(exception)
                if exception.code() == &GraphqlQueryRunnerExceptionCode::FieldNotFound
        ));
    }

    #[test]
    fn spec_rejects_malformed_entries_in_strict_mode() {
        let (field_by_id, object_by_id, root_object) = fixture();
        let fixture = Fixture {
            field_by_id,
            object_by_id,
            root_object,
        };
        let message_of = |order_by: Value| -> String {
            fixture
                .resolve(Some(&[order_by]), true, false, None)
                .unwrap_err()
                .message()
                .to_string()
        };
        assert_eq!(
            message_of(json!({"closeDate": {"nested": "value"}})),
            "Scalar field \"closeDate\" requires a direction value (AscNullsFirst, AscNullsLast, DescNullsFirst, DescNullsLast)"
        );
        assert_eq!(
            message_of(json!({"fullName": "AscNullsLast"})),
            "Composite field \"fullName\" requires subfield ordering (e.g., { fullName: { subFieldName: 'AscNullsFirst' } })"
        );
        assert_eq!(
            message_of(json!({"fullName": {"unknownSub": "AscNullsLast"}})),
            "Sub field \"unknownSub\" not found for composite field \"fullName\""
        );
        assert_eq!(
            message_of(json!({"company": "AscNullsLast"})),
            "Relation field \"company\" requires nested field ordering (e.g., { company: { fieldName: 'AscNullsFirst' } })"
        );
    }

    #[test]
    fn spec_excludes_raw_json_leaves_from_cursor_use() {
        let (field_by_id, object_by_id, root_object) = fixture();
        let fixture = Fixture {
            field_by_id,
            object_by_id,
            root_object,
        };
        let order_by = vec![
            json!({"company": {"name": "AscNullsLast"}}),
            json!({"domainName": {"primaryLinkUrl": "AscNullsLast"}}),
            json!({"domainName": {"secondaryLinks": "AscNullsLast"}}),
            json!({"id": "AscNullsFirst"}),
        ];
        let leaves = fixture
            .resolve(Some(&order_by), false, false, None)
            .unwrap();
        let carrying: Vec<String> = leaves
            .iter()
            .filter(|leaf| check_if_leaf_can_carry_cursor_value(leaf))
            .map(|leaf| leaf.path.join("."))
            .collect();
        assert_eq!(
            carrying,
            vec!["company.name", "domainName.primaryLinkUrl", "id"]
        );
    }

    #[test]
    fn spec_resolves_target_field_and_composite_property_with_object_maps() {
        let (field_by_id, object_by_id, root_object) = fixture();
        let fixture = Fixture {
            field_by_id,
            object_by_id,
            root_object,
        };
        let order_by = vec![
            json!({"company": {"name": "AscNullsLast"}}),
            json!({"company": {"contactName": {"firstName": "AscNullsLast"}}}),
        ];
        let leaves = fixture.resolve(Some(&order_by), false, true, None).unwrap();
        assert_eq!(leaves.len(), 2);

        let (scalar_target, composite_target) = (&leaves[0], &leaves[1]);
        assert_eq!(scalar_target.path, vec!["company", "name"]);
        match &scalar_target.kind {
            OrderByLeafKind::Relation {
                target_field_metadata,
                target_composite_property,
            } => {
                assert_eq!(target_field_metadata.unwrap().id, "company-name-id");
                assert_eq!(target_composite_property, &None);
            }
            other => panic!("wrong kind: {other:?}"),
        }
        assert_eq!(
            composite_target.path,
            vec!["company", "contactName", "firstName"]
        );
        match &composite_target.kind {
            OrderByLeafKind::Relation {
                target_field_metadata,
                target_composite_property,
            } => {
                assert_eq!(target_field_metadata.unwrap().id, "company-contactname-id");
                assert_eq!(target_composite_property.unwrap().name, "firstName");
            }
            other => panic!("wrong kind: {other:?}"),
        }
    }

    #[test]
    fn spec_rejects_unknown_or_malformed_target_orderings_in_strict_mode() {
        let (field_by_id, object_by_id, root_object) = fixture();
        let fixture = Fixture {
            field_by_id,
            object_by_id,
            root_object,
        };
        let message_of = |order_by: Value| -> String {
            fixture
                .resolve(Some(&[order_by]), true, true, None)
                .unwrap_err()
                .message()
                .to_string()
        };
        assert_eq!(
            message_of(json!({"company": {"unknownField": "AscNullsLast"}})),
            "Nested field \"unknownField\" not found in target object \"company\""
        );
        assert_eq!(
            message_of(json!({"company": {"name": {"nested": "AscNullsLast"}}})),
            "Field \"company.name\" does not support nested ordering"
        );
        assert_eq!(
            message_of(json!({"company": {"contactName": {"unknownSub": "AscNullsLast"}}})),
            "Composite field \"company.contactName\" requires one of its sub fields to be ordered"
        );
    }

    // The three permission cases: the hook carries the check (permission
    // hook not ported), and a rejection stops the walk.
    #[test]
    fn spec_rejects_ordering_by_an_unreadable_root_field() {
        let (field_by_id, object_by_id, root_object) = fixture();
        let fixture = Fixture {
            field_by_id,
            object_by_id,
            root_object,
        };
        let assert_readable = |_: &PortObjectMetadata, field: &PortFieldMetadata| {
            if field.id == "closedate-id" {
                Err(PortError::BadRequest(
                    "Role does not have permission to read field".to_string(),
                ))
            } else {
                Ok(())
            }
        };
        let order_by = vec![json!({"closeDate": "AscNullsLast"})];
        let error = fixture
            .resolve(Some(&order_by), false, false, Some(&assert_readable))
            .unwrap_err();
        assert!(error.message().contains("does not have permission"));
    }

    #[test]
    fn spec_rejects_ordering_by_an_unreadable_relation_target_field() {
        let (field_by_id, object_by_id, root_object) = fixture();
        let fixture = Fixture {
            field_by_id,
            object_by_id,
            root_object,
        };
        let assert_readable = |_: &PortObjectMetadata, field: &PortFieldMetadata| {
            if field.id == "company-name-id" {
                Err(PortError::BadRequest(
                    "Role does not have permission to read field".to_string(),
                ))
            } else {
                Ok(())
            }
        };
        let order_by = vec![json!({"company": {"name": "AscNullsLast"}})];
        let error = fixture
            .resolve(Some(&order_by), false, true, Some(&assert_readable))
            .unwrap_err();
        assert!(error.message().contains("does not have permission"));
    }

    #[test]
    fn spec_rejects_timeline_activity_properties_through_a_relation() {
        // An activity -> properties (RAW_JSON) relation whose walk first
        // resolves the ROOT activity field readable, then a restricted
        // company.name field is never reached... upstream asserts the
        // PERMISSION failure fires on the root field when the restricted id
        // matches nothing on this walk; the meaningful port is that the
        // hook applies to every resolved field, root and target alike.
        let (mut field_by_id, mut object_by_id, root_object) = fixture();

        let mut activity_field = field("activity-id", "activity", FieldType::Relation);
        activity_field.relation_target_object_metadata_id =
            Some("timeline-activity-object-id".to_string());
        activity_field.settings.relation_type = Some(RelationType::ManyToOne);
        let mut properties_field = field("properties-id", "properties", FieldType::RawJson);
        properties_field.object_metadata_id = "timeline-activity-object-id".to_string();
        field_by_id.insert(activity_field.id.clone(), activity_field);
        field_by_id.insert(properties_field.id.clone(), properties_field);

        let timeline_activity_object = PortObjectMetadata {
            id: "timeline-activity-object-id".to_string(),
            name_singular: "timelineActivity".to_string(),
            field_ids: vec!["properties-id".to_string()],
        };
        object_by_id.insert(
            timeline_activity_object.id.clone(),
            timeline_activity_object,
        );

        let mut root = root_object;
        root.field_ids.push("activity-id".to_string());

        let fixture = Fixture {
            field_by_id,
            object_by_id,
            root_object: root,
        };
        // Upstream's hook ALSO carries the timeline-activity rule
        // (assertTimelineActivityPropertiesAreQueryableOrThrow), which is
        // what this case exercises: emulated here.
        let assert_readable = |object: &PortObjectMetadata, field: &PortFieldMetadata| {
            if object.name_singular == "timelineActivity" && field.name == "properties" {
                Err(PortError::BadRequest(
                    "Role does not have permission to read field".to_string(),
                ))
            } else {
                Ok(())
            }
        };
        let order_by = vec![json!({"activity": {"properties": "AscNullsLast"}})];
        let error = fixture
            .resolve(Some(&order_by), false, true, Some(&assert_readable))
            .unwrap_err();
        assert!(error.message().contains("does not have permission"));
    }

    #[test]
    fn spec_rejects_a_relation_entry_with_no_valid_nested_direction() {
        let (field_by_id, object_by_id, root_object) = fixture();
        let fixture = Fixture {
            field_by_id,
            object_by_id,
            root_object,
        };
        let error = fixture
            .resolve(Some(&[json!({"company": {"name": 5}})]), true, false, None)
            .unwrap_err();
        assert_eq!(
            error.message(),
            "Relation field \"company\" requires nested field ordering (e.g., { company: { fieldName: 'AscNullsFirst' } })"
        );
    }

    #[test]
    fn spec_get_cursor_value_for_leaf_reads_nested_and_legacy_dotted() {
        let (field_by_id, object_by_id, root_object) = fixture();
        let fixture = Fixture {
            field_by_id,
            object_by_id,
            root_object,
        };
        let leaves = fixture
            .resolve(
                Some(&[json!({"fullName": {"firstName": "AscNullsLast"}})]),
                false,
                false,
                None,
            )
            .unwrap();
        let leaf = &leaves[0];

        assert_eq!(
            get_cursor_value_for_leaf(
                json!({"fullName": {"firstName": "Ada"}})
                    .as_object()
                    .unwrap(),
                leaf
            )
            .cloned()
            .unwrap(),
            json!("Ada")
        );
        // Null reads back as null, not undefined.
        assert_eq!(
            get_cursor_value_for_leaf(
                json!({"fullName": {"firstName": null}})
                    .as_object()
                    .unwrap(),
                leaf
            )
            .cloned()
            .unwrap(),
            Value::Null
        );
        assert_eq!(
            get_cursor_value_for_leaf(json!({}).as_object().unwrap(), leaf),
            None
        );
        // Legacy dotted key.
        assert_eq!(
            get_cursor_value_for_leaf(
                json!({"fullName.firstName": "Ada"}).as_object().unwrap(),
                leaf
            )
            .cloned()
            .unwrap(),
            json!("Ada")
        );
    }

    // ---- golden replay (eck/contract/js-golden/resolve-order-by-leaves.json)

    fn leaf_value(leaf: &OrderByLeaf<'_>) -> Value {
        let (kind, target_field, composite, target_composite) = match &leaf.kind {
            OrderByLeafKind::Scalar => ("scalar", None, None, None),
            OrderByLeafKind::Composite { composite_property } => (
                "composite",
                None,
                Some(composite_property.name.to_string()),
                None,
            ),
            OrderByLeafKind::Relation {
                target_field_metadata,
                target_composite_property,
            } => (
                "relation",
                target_field_metadata.map(|field| field.id.clone()),
                None,
                target_composite_property.map(|property| property.name.to_string()),
            ),
        };
        json!({
            "path": leaf.path,
            "direction": leaf.direction.as_str(),
            "kind": kind,
            "fieldMetadataId": leaf.field_metadata.id,
            "targetFieldMetadataId": target_field,
            "compositePropertyName": composite,
            "targetCompositePropertyName": target_composite,
            "canCarryCursorValue": check_if_leaf_can_carry_cursor_value(leaf),
        })
    }

    #[test]
    fn golden_resolve_order_by_leaves() {
        use crate::golden::{self, clean, Outcome};
        use crate::golden_fixtures::Fixture;

        let golden = golden::load(include_str!(
            "../../../contract/js-golden/resolve-order-by-leaves.json"
        ));
        let stats = golden::replay("resolve-order-by-leaves", &golden, |row| {
            let fixture = Fixture::of(&golden.fixtures, row.fixture.as_deref());
            let Some(object) = fixture.objects.get(&fixture.root) else {
                return Outcome::Unsupported("root object".into());
            };
            let with_object_maps = row.input["withObjectMaps"].as_bool().unwrap_or(false);
            let context = ResolveOrderByContext {
                object,
                field_by_id: &fixture.fields,
                object_by_id: with_object_maps.then_some(&fixture.objects),
                assert_field_is_readable: None,
            };
            let order_by = match clean(&row.input["orderBy"]) {
                Ok(value) => value.and_then(|v| v.as_array().cloned()),
                Err(why) => return Outcome::Unsupported(why),
            };
            let strict = row.input["strictValidation"].as_bool().unwrap_or(false);
            match resolve_order_by_leaves(order_by.as_deref(), &context, strict) {
                Ok(leaves) => Outcome::Output(json!({
                    "leaves": leaves.iter().map(leaf_value).collect::<Vec<_>>(),
                    "rebuiltOrderBy": build_order_by_from_leaves(&leaves),
                })),
                Err(error) => Outcome::Throws {
                    message: error.message().to_string(),
                    code: error.code().map(String::from),
                    user_friendly_message: error.user_friendly_message().map(String::from),
                },
            }
        });
        assert_eq!(stats.replayed, 1508);
    }
}
