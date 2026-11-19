//! Q-029 `available_aggregations`: the aggregate fields the GraphQL API offers for an object.
//!
//! Ports
//! - `packages/twenty-server/src/engine/api/graphql/workspace-schema-builder/utils/get-available-aggregations-from-object-fields.util.ts`
//!   -> [`get_available_aggregations_from_object_fields`] (the `AggregationField` type -> [`AggregationField`]),
//! - `packages/twenty-server/src/engine/twenty-orm/utils/get-subfields-for-aggregate-operation.util.ts`
//!   -> [`get_subfields_for_aggregate_operation`],
//! - `packages/twenty-shared/src/utils/fieldMetadata/isFieldMetadataDateKind.ts`
//!   -> [`is_field_metadata_date_kind`],
//! - `packages/twenty-shared/src/types/AggregateOperations.ts` -> [`AggregateOperation`],
//!   `FIELD_FOR_TOTAL_COUNT_AGGREGATE_OPERATION` (`constants/FieldForTotalCountAggregateOperation.ts`) = `'id'`.
//!
//! The GraphQL scalar types become [`AggregateScalar`] (`GraphQLInt` -> `Int`, `GraphQLFloat` -> `Float`,
//! `GraphQLISODateTime` -> `IsoDateTime`, whose GraphQL name is `DateTime`).
//!
//! The result is an ordered map in JS own-key order, because the order is the order of the generated schema:
//! `Vec<(String, AggregationField)>`. Upstream assigns `acc[key] = ...`, so a key that is already there keeps its
//! FIRST position and takes the LATER value (two fields whose capitalised names agree, or a CURRENCY `price`
//! against a NUMBER `priceAmountMicros`, both give `minPriceAmountMicros`): [`AggregationMap::set`] does exactly
//! that, and golden rows pin it. No key can be integer-like (they all start with a letter), so JS's integer-key
//! ordering never applies.
//!
//! Replayed: `available-aggregations.json` (upstream's real functions on every field type, odd type strings,
//! names that collide, random lists). Not covered: a field `type` that is not a string (the typed API cannot hold
//! it; `null`, `undefined` and a number answer "not a composite, not a date kind" in the rows, and the replay maps
//! them to an unknown type, which answers the same by construction).

use crate::shared_basics::capitalize;
use crm_core::metadata::FieldType;

/// `FIELD_FOR_TOTAL_COUNT_AGGREGATE_OPERATION`.
pub const FIELD_FOR_TOTAL_COUNT_AGGREGATE_OPERATION: &str = "id";

/// `AggregateOperations` (`twenty-shared/src/types/AggregateOperations.ts`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AggregateOperation {
    Min,
    Max,
    Avg,
    Sum,
    Count,
    CountUniqueValues,
    CountEmpty,
    CountNotEmpty,
    CountTrue,
    CountFalse,
    PercentageEmpty,
    PercentageNotEmpty,
}

impl AggregateOperation {
    /// The exact upstream string.
    pub const fn as_str(self) -> &'static str {
        match self {
            AggregateOperation::Min => "MIN",
            AggregateOperation::Max => "MAX",
            AggregateOperation::Avg => "AVG",
            AggregateOperation::Sum => "SUM",
            AggregateOperation::Count => "COUNT",
            AggregateOperation::CountUniqueValues => "COUNT_UNIQUE_VALUES",
            AggregateOperation::CountEmpty => "COUNT_EMPTY",
            AggregateOperation::CountNotEmpty => "COUNT_NOT_EMPTY",
            AggregateOperation::CountTrue => "COUNT_TRUE",
            AggregateOperation::CountFalse => "COUNT_FALSE",
            AggregateOperation::PercentageEmpty => "PERCENTAGE_EMPTY",
            AggregateOperation::PercentageNotEmpty => "PERCENTAGE_NOT_EMPTY",
        }
    }
}

/// The GraphQL scalar of an aggregate field.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AggregateScalar {
    /// `GraphQLInt`.
    Int,
    /// `GraphQLFloat`.
    Float,
    /// `GraphQLISODateTime` (named `DateTime` in the schema).
    IsoDateTime,
}

impl AggregateScalar {
    /// The scalar's GraphQL type name.
    pub const fn graphql_name(self) -> &'static str {
        match self {
            AggregateScalar::Int => "Int",
            AggregateScalar::Float => "Float",
            AggregateScalar::IsoDateTime => "DateTime",
        }
    }
}

/// `AggregationField`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AggregationField {
    pub scalar: AggregateScalar,
    pub description: String,
    pub from_field: String,
    pub from_field_type: FieldType,
    pub from_sub_fields: Option<Vec<String>>,
    pub sub_field_for_numeric_operation: Option<String>,
    pub aggregate_operation: AggregateOperation,
}

/// The `Record<string, AggregationField>` accumulator: insertion order of the FIRST assignment of each key.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AggregationMap {
    entries: Vec<(String, AggregationField)>,
}

impl AggregationMap {
    /// `acc[key] = value`: overwrite in place, or append.
    pub fn set(&mut self, key: String, value: AggregationField) {
        match self
            .entries
            .iter_mut()
            .find(|(existing, _)| *existing == key)
        {
            Some(slot) => slot.1 = value,
            None => self.entries.push((key, value)),
        }
    }

    /// The entries in key order.
    pub fn entries(&self) -> &[(String, AggregationField)] {
        &self.entries
    }

    /// `acc[key]`.
    pub fn get(&self, key: &str) -> Option<&AggregationField> {
        self.entries
            .iter()
            .find(|(existing, _)| existing == key)
            .map(|(_, value)| value)
    }
}

/// What the function reads of an `OrmFlatFieldMetadata`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AggregationInputField {
    pub name: String,
    pub field_type: FieldType,
}

/// `isFieldMetadataDateKind` (`isFieldMetadataDateKind.ts:3-11`): DATE or DATE_TIME; `None` is `undefined`.
pub fn is_field_metadata_date_kind(field_metadata_type: Option<&FieldType>) -> bool {
    matches!(
        field_metadata_type,
        Some(FieldType::Date) | Some(FieldType::DateTime)
    )
}

/// `getSubfieldsForAggregateOperation`: the sub-fields an aggregate reads of a composite type, `None`
/// (`undefined`) for every non-composite type. Upstream's `default: throw new Error('Unsupported composite field
/// type: ...')` is unreachable: `isCompositeFieldMetadataType` lists exactly the eight types the switch handles.
pub fn get_subfields_for_aggregate_operation(field_type: &FieldType) -> Option<Vec<&'static str>> {
    Some(match field_type {
        FieldType::Currency => vec!["amountMicros", "currencyCode"],
        FieldType::FullName => vec!["firstName", "lastName"],
        FieldType::Address => vec![
            "addressStreet1",
            "addressStreet2",
            "addressCity",
            "addressPostcode",
            "addressState",
            "addressCountry",
            "addressLat",
            "addressLng",
        ],
        FieldType::Links => vec!["primaryLinkUrl"],
        FieldType::Actor => vec!["workspaceMemberId", "source"],
        FieldType::Emails => vec!["primaryEmail"],
        FieldType::Phones => vec![
            "primaryPhoneNumber",
            "primaryPhoneCountryCode",
            "primaryPhoneCallingCode",
        ],
        FieldType::RichText => vec!["blocknote", "markdown", "tiptap"],
        _ => return None,
    })
}

fn owned(sub_fields: Option<Vec<&'static str>>) -> Option<Vec<String>> {
    sub_fields.map(|list| list.into_iter().map(String::from).collect())
}

/// `getAvailableAggregationsFromObjectFields`: `totalCount` first, then for every field that is not a RELATION
/// (a MORPH_RELATION is not skipped) the generic aggregates and the type-specific ones, in upstream's order.
pub fn get_available_aggregations_from_object_fields(
    fields: &[AggregationInputField],
) -> AggregationMap {
    let mut acc = AggregationMap::default();
    acc.set(
        "totalCount".to_string(),
        AggregationField {
            scalar: AggregateScalar::Int,
            description: "Total number of records in the connection".to_string(),
            from_field: FIELD_FOR_TOTAL_COUNT_AGGREGATE_OPERATION.to_string(),
            from_field_type: FieldType::Uuid,
            from_sub_fields: None,
            sub_field_for_numeric_operation: None,
            aggregate_operation: AggregateOperation::Count,
        },
    );

    for field in fields {
        if field.field_type == FieldType::Relation {
            continue;
        }
        let name = field.name.as_str();
        let cap = capitalize(name);
        let from_sub_fields = owned(get_subfields_for_aggregate_operation(&field.field_type));
        let make = |scalar: AggregateScalar,
                    description: String,
                    from_sub_fields: Option<Vec<String>>,
                    sub_field_for_numeric_operation: Option<String>,
                    aggregate_operation: AggregateOperation| AggregationField {
            scalar,
            description,
            from_field: name.to_string(),
            from_field_type: field.field_type.clone(),
            from_sub_fields,
            sub_field_for_numeric_operation,
            aggregate_operation,
        };
        let simple = |scalar: AggregateScalar, description: String, op: AggregateOperation| {
            make(scalar, description, None, None, op)
        };

        let generic = [
            (
                "countUniqueValues",
                AggregateScalar::Int,
                format!("Number of unique values for {name}"),
                AggregateOperation::CountUniqueValues,
            ),
            (
                "countEmpty",
                AggregateScalar::Int,
                format!("Number of empty values for {name}"),
                AggregateOperation::CountEmpty,
            ),
            (
                "countNotEmpty",
                AggregateScalar::Int,
                format!("Number of non-empty values for {name}"),
                AggregateOperation::CountNotEmpty,
            ),
            (
                "percentageEmpty",
                AggregateScalar::Float,
                format!("Percentage of empty values for {name}"),
                AggregateOperation::PercentageEmpty,
            ),
            (
                "percentageNotEmpty",
                AggregateScalar::Float,
                format!("Percentage of non-empty values for {name}"),
                AggregateOperation::PercentageNotEmpty,
            ),
        ];
        for (prefix, scalar, description, op) in generic {
            acc.set(
                format!("{prefix}{cap}"),
                make(scalar, description, from_sub_fields.clone(), None, op),
            );
        }

        if is_field_metadata_date_kind(Some(&field.field_type)) {
            acc.set(
                format!("min{cap}"),
                simple(
                    AggregateScalar::IsoDateTime,
                    format!("Earliest date contained in the field {name}"),
                    AggregateOperation::Min,
                ),
            );
            acc.set(
                format!("max{cap}"),
                simple(
                    AggregateScalar::IsoDateTime,
                    format!("Latest date contained in the field {name}"),
                    AggregateOperation::Max,
                ),
            );
        }

        match field.field_type {
            FieldType::Boolean => {
                acc.set(
                    format!("countTrue{cap}"),
                    simple(
                        AggregateScalar::Int,
                        format!("Count of true values in the field {name}"),
                        AggregateOperation::CountTrue,
                    ),
                );
                acc.set(
                    format!("countFalse{cap}"),
                    simple(
                        AggregateScalar::Int,
                        format!("Count of false values in the field {name}"),
                        AggregateOperation::CountFalse,
                    ),
                );
            }
            FieldType::Number => {
                let table = [
                    (
                        "min",
                        format!("Minimum amount contained in the field {name}"),
                        AggregateOperation::Min,
                    ),
                    (
                        "max",
                        format!("Maximum amount contained in the field {name}"),
                        AggregateOperation::Max,
                    ),
                    (
                        "avg",
                        format!("Average amount contained in the field {name}"),
                        AggregateOperation::Avg,
                    ),
                    (
                        "sum",
                        format!("Sum of amounts contained in the field {name}"),
                        AggregateOperation::Sum,
                    ),
                ];
                for (prefix, description, op) in table {
                    acc.set(
                        format!("{prefix}{cap}"),
                        simple(AggregateScalar::Float, description, op),
                    );
                }
            }
            FieldType::Rating => {
                let table = [
                    (
                        "min",
                        format!("Minimum rating contained in the field {name}"),
                        AggregateOperation::Min,
                    ),
                    (
                        "max",
                        format!("Maximum rating contained in the field {name}"),
                        AggregateOperation::Max,
                    ),
                    (
                        "avg",
                        format!("Average rating contained in the field {name}"),
                        AggregateOperation::Avg,
                    ),
                ];
                for (prefix, description, op) in table {
                    acc.set(
                        format!("{prefix}{cap}"),
                        simple(AggregateScalar::Float, description, op),
                    );
                }
            }
            FieldType::Currency => {
                // upstream's description of `max` reads "Maximal amount ..."
                let table = [
                    (
                        "min",
                        format!("Minimum amount contained in the field {name}"),
                        AggregateOperation::Min,
                    ),
                    (
                        "max",
                        format!("Maximal amount contained in the field {name}"),
                        AggregateOperation::Max,
                    ),
                    (
                        "sum",
                        format!("Sum of amounts contained in the field {name}"),
                        AggregateOperation::Sum,
                    ),
                    (
                        "avg",
                        format!("Average amount contained in the field {name}"),
                        AggregateOperation::Avg,
                    ),
                ];
                for (prefix, description, op) in table {
                    acc.set(
                        format!("{prefix}{cap}AmountMicros"),
                        make(
                            AggregateScalar::Float,
                            description,
                            owned(get_subfields_for_aggregate_operation(&field.field_type)),
                            Some("amountMicros".to_string()),
                            op,
                        ),
                    );
                }
            }
            _ => {}
        }
    }
    acc
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};

    // ---- isFieldMetadataDateKind.test.ts: 4 `it` / 4 `expect` -----------------------------------------------------

    #[test]
    fn should_return_true_for_date_type() {
        assert!(is_field_metadata_date_kind(Some(&FieldType::Date)));
    }

    #[test]
    fn should_return_true_for_date_time_type() {
        assert!(is_field_metadata_date_kind(Some(&FieldType::DateTime)));
    }

    #[test]
    fn should_return_false_for_text_type() {
        assert!(!is_field_metadata_date_kind(Some(&FieldType::Text)));
    }

    #[test]
    fn should_return_false_for_undefined() {
        assert!(!is_field_metadata_date_kind(None));
    }

    // ---- own -------------------------------------------------------------------------------------------------------

    fn field(name: &str, field_type: FieldType) -> AggregationInputField {
        AggregationInputField {
            name: name.to_string(),
            field_type,
        }
    }

    fn keys(map: &AggregationMap) -> Vec<&str> {
        map.entries().iter().map(|(key, _)| key.as_str()).collect()
    }

    #[test]
    fn empty_field_list_has_only_the_total_count() {
        let map = get_available_aggregations_from_object_fields(&[]);
        assert_eq!(keys(&map), vec!["totalCount"]);
        let total = map.get("totalCount").unwrap();
        assert_eq!(total.from_field, "id");
        assert_eq!(total.from_field_type, FieldType::Uuid);
        assert_eq!(total.aggregate_operation, AggregateOperation::Count);
    }

    #[test]
    fn relation_is_skipped_morph_relation_is_not() {
        let map = get_available_aggregations_from_object_fields(&[
            field("company", FieldType::Relation),
            field("owner", FieldType::MorphRelation),
        ]);
        assert!(map.get("countEmptyCompany").is_none());
        assert!(map.get("countEmptyOwner").is_some());
    }

    #[test]
    fn a_repeated_key_keeps_its_first_position_and_takes_the_later_value() {
        // CURRENCY `price` and NUMBER `priceAmountMicros` both produce `minPriceAmountMicros`
        let map = get_available_aggregations_from_object_fields(&[
            field("price", FieldType::Currency),
            field("priceAmountMicros", FieldType::Number),
        ]);
        let position = keys(&map)
            .iter()
            .position(|key| *key == "minPriceAmountMicros")
            .unwrap();
        assert_eq!(
            keys(&map)
                .iter()
                .filter(|key| **key == "minPriceAmountMicros")
                .count(),
            1
        );
        let value = &map.entries()[position].1;
        // the NUMBER field is later: its value wins
        assert_eq!(value.from_field, "priceAmountMicros");
        assert_eq!(value.sub_field_for_numeric_operation, None);
    }

    #[test]
    fn scalar_names() {
        assert_eq!(AggregateScalar::IsoDateTime.graphql_name(), "DateTime");
        assert_eq!(
            AggregateOperation::CountNotEmpty.as_str(),
            "COUNT_NOT_EMPTY"
        );
    }

    /// The golden test: every row of available-aggregations.json.
    #[test]
    fn golden_available_aggregations() {
        use crate::golden::{self, tag, Outcome};

        let golden = golden::load(include_str!(
            "../../../contract/js-golden/available-aggregations.json"
        ));
        // a field type the typed API cannot hold (null, undefined, a number) answers like an unknown type
        let type_of = |value: &Value| -> FieldType {
            match value.as_str() {
                Some(text) => FieldType::from_upstream(text),
                None => FieldType::Unknown(format!("<not a string: {value}>")),
            }
        };
        let stats = golden::replay("available-aggregations", &golden, |row| {
            let output = match row.function.as_deref().unwrap_or_default() {
                "getAvailableAggregationsFromObjectFields" => {
                    let fields: Vec<AggregationInputField> = row.input["fields"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .map(|f| AggregationInputField {
                            name: f["name"].as_str().unwrap_or_default().to_string(),
                            field_type: type_of(&f["type"]),
                        })
                        .collect();
                    let map = get_available_aggregations_from_object_fields(&fields);
                    Value::Array(
                        map.entries()
                            .iter()
                            .map(|(key, value)| {
                                let mut object = serde_json::Map::new();
                                object.insert("type".into(), json!(value.scalar.graphql_name()));
                                object.insert("description".into(), json!(value.description));
                                object.insert("fromField".into(), json!(value.from_field));
                                object.insert(
                                    "fromFieldType".into(),
                                    json!(value.from_field_type.as_upstream()),
                                );
                                if let Some(sub_fields) = &value.from_sub_fields {
                                    object.insert("fromSubFields".into(), json!(sub_fields));
                                }
                                if let Some(sub_field) = &value.sub_field_for_numeric_operation {
                                    object.insert(
                                        "subFieldForNumericOperation".into(),
                                        json!(sub_field),
                                    );
                                }
                                object.insert(
                                    "aggregateOperation".into(),
                                    json!(value.aggregate_operation.as_str()),
                                );
                                json!([key, Value::Object(object)])
                            })
                            .collect(),
                    )
                }
                "getSubfieldsForAggregateOperation" => {
                    match get_subfields_for_aggregate_operation(&type_of(&row.input["fieldType"])) {
                        Some(list) => json!(list),
                        None => golden::undefined(),
                    }
                }
                "isFieldMetadataDateKind" => {
                    let value = &row.input["fieldType"];
                    let field_type = if tag(value) == Some("undefined") {
                        None
                    } else {
                        Some(type_of(value))
                    };
                    json!(is_field_metadata_date_kind(field_type.as_ref()))
                }
                other => return Outcome::Unsupported(format!("function {other:?}")),
            };
            Outcome::Output(output)
        });
        assert_eq!(stats.replayed, 598);
        assert_eq!(stats.not_expressible, 0);
    }
}
