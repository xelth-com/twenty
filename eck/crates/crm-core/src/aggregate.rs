//! The aggregate fields of a connection (`countNotEmptyAddress`,
//! `percentageEmptyPhones`, `countUniqueValuesEmails`, `minCreatedAt`, ...):
//! which field and operation a name means, and the statement text for it.
//!
//! The reference computes each over the columns of the field (upstream's
//! `process-aggregate.helper.ts` and `get-subfields-for-aggregate-operation`):
//! for a composite field a fixed list of its parts, `NULLIF(CONCAT(columns),
//! '')` as the value, so a row is *empty* when every column of the field is
//! null (or an empty text) and the rest of the arithmetic is over the rows of
//! the filtered set: `count(*) = 0` gives `null`, otherwise
//!
//! - `countNotEmpty` = rows with a value, `countEmpty` = the other rows,
//! - `percentageNotEmpty` / `percentageEmpty` = those over all rows,
//! - `countUniqueValues` = the distinct values (of the concatenation),
//! - `min` / `max` of a date-time field.
//!
//! What is not served is refused by name: other operations (`sum`, `avg`, a
//! numeric `min`, `countTrue`), fields whose emptiness differs between
//! Postgres and this store (lists and JSON, which Postgres holds as `{}` and
//! `[]` and we hold as null), and `countUniqueValues` of a field of several
//! columns (a distinct count of concatenations).

use crate::leaf::{is_identifier, Leaf, LeafKind};
use crate::metadata::{composite_sub_fields, FieldType, ObjectMetadata};
use crate::Unsupported;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AggregateOp {
    CountUniqueValues,
    CountEmpty,
    CountNotEmpty,
    PercentageEmpty,
    PercentageNotEmpty,
    Min,
    Max,
}

/// One aggregate field of a selection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Aggregate {
    pub op: AggregateOp,
    /// The field the name was made from, for messages.
    pub field: String,
    /// The columns of the field the operation reads, as paths below `data`.
    pub columns: Vec<Vec<String>>,
}

const PREFIXES: [(&str, AggregateOp); 7] = [
    ("countUniqueValues", AggregateOp::CountUniqueValues),
    ("countNotEmpty", AggregateOp::CountNotEmpty),
    ("countEmpty", AggregateOp::CountEmpty),
    ("percentageNotEmpty", AggregateOp::PercentageNotEmpty),
    ("percentageEmpty", AggregateOp::PercentageEmpty),
    ("min", AggregateOp::Min),
    ("max", AggregateOp::Max),
];

fn capitalize(name: &str) -> String {
    let mut chars = name.chars();
    match chars.next() {
        Some(first) => format!("{}{}", first.to_uppercase(), chars.as_str()),
        None => String::new(),
    }
}

/// The parts of a composite field an aggregate reads
/// (`getSubfieldsForAggregateOperation`).
fn aggregate_parts(field_type: &FieldType) -> Option<&'static [&'static str]> {
    Some(match field_type {
        FieldType::Currency => &["amountMicros", "currencyCode"],
        FieldType::FullName => &["firstName", "lastName"],
        FieldType::Address => &[
            "addressStreet1",
            "addressStreet2",
            "addressCity",
            "addressPostcode",
            "addressState",
            "addressCountry",
            "addressLat",
            "addressLng",
        ],
        FieldType::Links => &["primaryLinkUrl"],
        FieldType::Actor => &["workspaceMemberId", "source"],
        FieldType::Emails => &["primaryEmail"],
        FieldType::Phones => &[
            "primaryPhoneNumber",
            "primaryPhoneCountryCode",
            "primaryPhoneCallingCode",
        ],
        FieldType::RichText => &["blocknote", "markdown", "tiptap"],
        _ => return None,
    })
}

/// Whether a scalar field's emptiness is the same in Postgres and in this
/// store: text, ids, numbers, booleans, dates, enums - one value or null.
fn scalar_is_comparable(field_type: &FieldType) -> bool {
    matches!(
        field_type,
        FieldType::Text
            | FieldType::Uuid
            | FieldType::Number
            | FieldType::Position
            | FieldType::Boolean
            | FieldType::DateTime
            | FieldType::Date
            | FieldType::Select
            | FieldType::Rating
    )
}

/// Whether the reference's GraphQL schema has a connection field of this
/// name (upstream's `getAvailableAggregationsFromObjectFields`): for every
/// field that is not a `RELATION`, `countUniqueValues`, `countEmpty`,
/// `countNotEmpty`, `percentageEmpty` and `percentageNotEmpty`; `min` and
/// `max` of a date or date-time; `countTrue` and `countFalse` of a boolean;
/// `min`, `max`, `avg` and `sum` of a number; `min`, `max` and `avg` of a
/// rating; `min`, `max`, `sum` and `avg` of a currency's `AmountMicros`.
///
/// A name that is none of these is answered `null` by the reference, with no
/// error (asked: `people { fooBar }`, `opportunities { minTitle }`,
/// `people { countEmptyCompany }`, `tasks { countEmptyAssigneeId }` - all
/// `null`).
pub fn in_reference_schema(object: &ObjectMetadata, name: &str) -> bool {
    let is_name = |prefix: &str, field: &str, suffix: &str| {
        name.strip_prefix(prefix)
            .and_then(|rest| rest.strip_suffix(suffix))
            .is_some_and(|middle| middle == capitalize(field))
    };
    object
        .fields
        .iter()
        .filter(|field| field.field_type != FieldType::Relation)
        .any(|field| {
            let base = [
                "countUniqueValues",
                "countEmpty",
                "countNotEmpty",
                "percentageEmpty",
                "percentageNotEmpty",
            ]
            .iter()
            .any(|prefix| is_name(prefix, &field.name, ""));
            let extra: &[&str] = match field.field_type {
                FieldType::Date | FieldType::DateTime => &["min", "max"],
                FieldType::Boolean => &["countTrue", "countFalse"],
                FieldType::Number => &["min", "max", "avg", "sum"],
                FieldType::Rating => &["min", "max", "avg"],
                _ => &[],
            };
            let suffix = if field.field_type == FieldType::Currency {
                "AmountMicros"
            } else {
                ""
            };
            let currency: &[&str] = if field.field_type == FieldType::Currency {
                &["min", "max", "sum", "avg"]
            } else {
                &[]
            };
            base || extra.iter().any(|prefix| is_name(prefix, &field.name, ""))
                || currency
                    .iter()
                    .any(|prefix| is_name(prefix, &field.name, suffix))
        })
}

/// The aggregate a field name of a connection stands for.
pub fn parse(object: &ObjectMetadata, name: &str) -> Result<Aggregate, Unsupported> {
    let not_served = |why: &str| {
        Unsupported::new(format!(
            "the aggregate `{name}` of `{}`: {why}",
            object.name_plural
        ))
    };
    for (prefix, op) in PREFIXES {
        let Some(rest) = name.strip_prefix(prefix) else {
            continue;
        };
        for field in &object.fields {
            if !field.is_active || capitalize(&field.name) != rest {
                continue;
            }
            if field.field_type.is_relation() {
                continue;
            }
            if !is_identifier(&field.name) {
                return Err(not_served("the field's name is not a plain identifier"));
            }
            let columns: Vec<Vec<String>> = match aggregate_parts(&field.field_type) {
                Some(parts) => parts
                    .iter()
                    .filter(|part| {
                        composite_sub_fields(&field.field_type)
                            .iter()
                            .any(|sub| sub.name == **part)
                    })
                    .map(|part| vec![field.name.clone(), (*part).to_string()])
                    .collect(),
                None if scalar_is_comparable(&field.field_type) => vec![vec![field.name.clone()]],
                None => {
                    return Err(not_served(
                        "a list or JSON field (Postgres counts an empty list as a value, this store holds none)",
                    ))
                }
            };
            if columns.is_empty() {
                return Err(not_served("the field has no column to read"));
            }
            if matches!(op, AggregateOp::Min | AggregateOp::Max)
                && field.field_type != FieldType::DateTime
            {
                return Err(not_served("only a date-time field has a served min / max"));
            }
            if op == AggregateOp::CountUniqueValues && columns.len() != 1 {
                return Err(not_served(
                    "the reference counts distinct concatenations of several columns",
                ));
            }
            return Ok(Aggregate {
                op,
                field: field.name.clone(),
                columns,
            });
        }
    }
    Err(Unsupported::new(format!(
        "the aggregate or field `{name}` of `{}` (served: totalCount, countEmpty / countNotEmpty / \
         countUniqueValues / percentageEmpty / percentageNotEmpty of a field, min / max of a date-time field)",
        object.name_plural
    )))
}

impl Aggregate {
    /// The leaf of a column, for building text. Every segment is a stored key
    /// of the object: the field's own name and a part of its composite type.
    fn leaf(column: &[String]) -> Leaf {
        Leaf {
            path: column.to_vec(),
            display: column.join("."),
            kind: LeafKind::Other("an aggregated column"),
            null_equivalent_text: false,
            nullable: true,
            options: Vec::new(),
        }
    }

    /// The condition that is true for a row that has a value in any column. An empty text is no value: the reference
    /// reads each column as `NULLIF(CONCAT(columns), '')`, and the store keeps an `''` apart from a null (WP-052).
    pub fn non_empty_condition(&self) -> String {
        let parts: Vec<String> = self
            .columns
            .iter()
            .map(|column| {
                let p = Self::leaf(column).expr();
                format!("({p} != NONE AND {p} != NULL AND {p} != '')")
            })
            .collect();
        format!("({})", parts.join(" OR "))
    }

    /// The expression of the single column of a field read by `min`, `max`
    /// and `countUniqueValues`.
    pub fn single_column(&self) -> String {
        Self::leaf(&self.columns[0]).expr()
    }

    /// The number of rows with a value, over the total, as the reference
    /// computes the operation; `None` is `null` (no row at all).
    pub fn from_counts(&self, total: u64, non_empty: u64) -> Option<serde_json::Value> {
        if total == 0 {
            return None;
        }
        let whole = |n: u64| serde_json::Value::Number(n.into());
        match self.op {
            AggregateOp::CountNotEmpty => Some(whole(non_empty)),
            AggregateOp::CountEmpty => Some(whole(total - non_empty)),
            AggregateOp::PercentageNotEmpty => Some(fraction(non_empty as f64 / total as f64)),
            AggregateOp::PercentageEmpty => {
                Some(fraction((total - non_empty) as f64 / total as f64))
            }
            _ => None,
        }
    }
}

/// A number as JSON shows a JavaScript number: a whole one without a fraction.
fn fraction(value: f64) -> serde_json::Value {
    if value.fract() == 0.0 && value.abs() < 9.0e15 {
        serde_json::Value::Number((value as i64).into())
    } else {
        serde_json::Number::from_f64(value)
            .map_or(serde_json::Value::Null, serde_json::Value::Number)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::{company, person};
    use serde_json::json;

    #[test]
    fn names_resolve_to_a_field_an_operation_and_its_columns() {
        let p = person();
        let a = parse(&p, "countUniqueValuesEmails").unwrap();
        assert_eq!(a.op, AggregateOp::CountUniqueValues);
        assert_eq!(
            a.columns,
            vec![vec!["emails".to_string(), "primaryEmail".into()]]
        );
        let a = parse(&p, "countNotEmptyName").unwrap();
        assert_eq!(a.columns.len(), 2);
        let a = parse(&p, "percentageEmptyJobTitle").unwrap();
        assert_eq!(a.op, AggregateOp::PercentageEmpty);
        assert_eq!(a.columns, vec![vec!["jobTitle".to_string()]]);
        let a = parse(&p, "minCreatedAt").unwrap();
        assert_eq!(a.op, AggregateOp::Min);
        assert_eq!(parse(&p, "maxCreatedAt").unwrap().op, AggregateOp::Max);
        // countEmpty is not countNotEmpty
        assert_eq!(
            parse(&p, "countEmptyJobTitle").unwrap().op,
            AggregateOp::CountEmpty
        );
        assert_eq!(
            parse(&p, "percentageNotEmptyJobTitle").unwrap().op,
            AggregateOp::PercentageNotEmpty
        );
    }

    #[test]
    fn a_name_the_reference_schema_lacks_is_known_as_such() {
        let p = person();
        // in the reference's schema: refused or served by `parse`, never `null`
        for name in [
            "countEmptyJobTitle",
            "percentageNotEmptyName",
            "minCreatedAt",
            "maxDeletedAt",
            "countUniqueValuesEmails",
        ] {
            assert!(in_reference_schema(&p, name), "{name}");
        }
        // asked of the reference: all of these are answered `null`
        for name in [
            "fooBar",
            "countEmptyCompany",
            "countEmptyCompanyId",
            "minPosition",
            "sumPosition",
            "countTrueName",
            "minJobTitle",
            "avgCreatedAt",
            "countEmpty",
            "countemptyJobTitle",
        ] {
            assert!(!in_reference_schema(&p, name), "{name}");
        }
    }

    #[test]
    fn what_is_not_served_is_refused_by_name() {
        let p = person();
        for (name, needle) in [
            ("sumPosition", "sumPosition"),
            ("minPosition", "date-time"),
            ("countUniqueValuesName", "several columns"),
            ("countNotEmptyNope", "countNotEmptyNope"),
            ("countNotEmptyCompany", "countNotEmptyCompany"),
            ("avgCreatedAt", "avgCreatedAt"),
        ] {
            let m = parse(&p, name).unwrap_err().0;
            assert!(m.contains(needle), "{name}: {m}");
        }
        // a field that is a list or JSON
        let c = company();
        assert!(parse(&c, "countNotEmptyDomainName").is_ok());
    }

    #[test]
    fn the_condition_text_holds_only_stored_names() {
        let p = person();
        let a = parse(&p, "countNotEmptyName").unwrap();
        assert_eq!(
            a.non_empty_condition(),
            "((data.name.firstName != NONE AND data.name.firstName != NULL AND data.name.firstName != '') OR \
             (data.name.lastName != NONE AND data.name.lastName != NULL AND data.name.lastName != ''))"
        );
    }

    #[test]
    fn counts_become_the_values_the_reference_gives() {
        let p = person();
        let c =
            |name: &str, total, non_empty| parse(&p, name).unwrap().from_counts(total, non_empty);
        assert_eq!(c("countNotEmptyJobTitle", 10, 7), Some(json!(7)));
        assert_eq!(c("countEmptyJobTitle", 10, 7), Some(json!(3)));
        assert_eq!(c("percentageEmptyJobTitle", 10, 10), Some(json!(0)));
        assert_eq!(c("percentageEmptyJobTitle", 4, 3), Some(json!(0.25)));
        assert_eq!(
            c("percentageNotEmptyJobTitle", 3, 1),
            Some(json!(1.0 / 3.0))
        );
        // no row: null, whatever the operation
        assert_eq!(c("countNotEmptyJobTitle", 0, 0), None);
        assert_eq!(c("percentageEmptyJobTitle", 0, 0), None);
        // a whole percentage has no fraction, as a JavaScript number prints
        assert_eq!(c("percentageEmptyJobTitle", 4, 4).unwrap().to_string(), "0");
        assert_eq!(
            c("percentageNotEmptyJobTitle", 4, 4).unwrap().to_string(),
            "1"
        );
    }
}
