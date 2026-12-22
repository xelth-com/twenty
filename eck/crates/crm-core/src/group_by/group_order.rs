//! The order of the groups (WP-070 stage 2a, item 17; `docs/upstream/15` rules 15 to 19, decision 3): `orderBy` on the dimension and on
//! an aggregate, with the direction words and the place they give the null group, and the cut that the order now decides.
//!
//! `orderBy` is a list of objects (an object alone is a list of one); each object is applied key by key, in the order it holds them,
//! and the entries one after the other. A key is the grouped dimension (`{stage: Dir}`, `{amount: {amountMicros: Dir}}`) or
//! `aggregate: {<name>: Dir}`. A TEXT and a part of a composite is ordered by the reference's collation
//! (`crm-collate`, as `order::sort_by_text` does), a SELECT by the position of its options, a number numerically, a bigint by value; the null group goes first or last as the
//! word says, descending is the exact reverse of ascending. Ties are left to the reference's hash order: they are not contract.
//!
//! Served only where a recording shows the order or where nothing about it can differ: a dimension of another kind (a Boolean, a UUID,
//! a list) and a word that is no direction (where no recording gives its sentence) are refused by name. `totalCount` needs no field
//! and can always be ordered by.
//!
//! Stage 2c answers rule 19, word for word (the sentences are in `compat/group-by-rules.json`): a key that is no field of the object
//! (a join column is none), a field that is not grouped (a scalar, or the part of a composite), a grouped scalar given a text that is no
//! direction, a grouped date given a granularity that is not the grouping's or none, an aggregate the object has not - and accepts a plain
//! direction on a date grouped by a calendar granularity (`validate.order.date.plain`).

use std::cmp::Ordering;

use serde_json::Value;

use super::date::Granularity;
use super::dimension::{Dimension, DimensionKind};
use super::metrics::{metric_of, Metric};
use super::{unserved, Findings, GroupItem};
use crate::metadata::{composite_sub_fields, FieldMetadata, FieldType, ObjectMetadata};
use crate::order::Direction;
use crate::Unsupported;

/// What one key of the order reads in a group.
#[derive(Debug, Clone, PartialEq)]
pub enum OrderSource {
    /// The value of the dimension at this place of the grouping.
    Dimension(usize),
    /// An aggregate of the group: `key` is the response key it is selected under (`None` for `totalCount`, which is computed).
    Metric { key: Option<String>, metric: Metric },
}

#[derive(Debug, Clone, PartialEq)]
pub struct GroupOrderKey {
    pub source: OrderSource,
    pub direction: Direction,
}

fn refuse(detail: impl std::fmt::Display) -> Unsupported {
    unserved("group-order", detail)
}

fn direction_of(value: &Value, what: &str) -> Result<Direction, Unsupported> {
    value
        .as_str()
        .and_then(Direction::parse)
        .ok_or_else(|| refuse(format!("`{what}` given {value}: not a direction word")))
}

/// Whether a name begins as the reference's aggregate fields do.
fn looks_like_aggregate(name: &str) -> bool {
    [
        "sum",
        "avg",
        "min",
        "max",
        "count",
        "percentage",
        "totalCount",
    ]
    .iter()
    .any(|prefix| name.starts_with(prefix))
}

fn is_direction(value: &Value) -> bool {
    value.as_str().and_then(Direction::parse).is_some()
}

/// The word of an order key `given` for the grouped `dimension`: a direction for a scalar, `{part: Dir}` for the grouped part of a
/// composite, `{orderBy: Dir, granularity: G}` with the grouping's own granularity - or a plain direction - for a date (rule 17).
/// `None`: the reference answers a sentence of its own, pushed into `found`.
fn dimension_word(
    dimension: &Dimension,
    key: &str,
    given: &Value,
    found: &mut Findings,
) -> Result<Option<Direction>, Unsupported> {
    if let DimensionKind::Date(date) = &dimension.kind {
        return match given {
            // `validate.order.date.plain`: a plain direction orders the buckets; the ISO dates of a calendar granularity sort as
            // the calendar, the names of the "of the" granularities and the instant are not recorded
            Value::String(_) if is_direction(given) && !date.sorts_by_place() && dimension.kind.orderable() => {
                direction_of(given, key).map(Some)
            }
            Value::String(_) => Err(refuse(format!(
                "`{key}` given {given}: a plain direction is served on a date grouped by a calendar granularity only"
            ))),
            Value::Object(inner) => {
                let granularity = inner.get("granularity").and_then(Value::as_str);
                let word = inner.get("orderBy");
                match (inner.len(), word, granularity) {
                    // `order.opp.closeDate.MONTH.nogran`: no granularity, so `orderBy` is taken for a part of the date
                    (1, Some(word), None) if is_direction(word) => {
                        found.answer("order_not_grouped_part", vec![("field", "orderBy".to_owned())]);
                        Ok(None)
                    }
                    (2, Some(word), Some(granularity)) if dimension.kind.orderable() => {
                        if granularity == date.granularity.name() {
                            direction_of(word, key).map(Some)
                        } else if Granularity::parse(granularity).is_some() && is_direction(word) {
                            found.answer(
                                "order_date_granularity",
                                vec![("granularity", granularity.to_owned())],
                            );
                            Ok(None)
                        } else {
                            Err(refuse(format!(
                                "an order by `{key}` with the granularity {granularity}, which is no granularity or has no direction word (never recorded)"
                            )))
                        }
                    }
                    _ => Err(refuse(format!(
                        "`{key}` given {given}: only `{{orderBy, granularity}}` with the grouping's granularity is served"
                    ))),
                }
            }
            other => Err(refuse(format!("`{key}` given {other}"))),
        };
    }
    // a grouped scalar given a text that is no direction: the reference's sentence
    if dimension.path.len() == 1 {
        if let Value::String(word) = given {
            if Direction::parse(word).is_none() && scalar_kind_of(&dimension.kind) {
                found.answer("order_unknown_value", vec![("value", word.clone())]);
                return Ok(None);
            }
        }
    }
    if !dimension.kind.orderable() {
        return Err(refuse(format!(
            "an order by `{key}`: no recording shows the order of this kind of dimension"
        )));
    }
    let word = match dimension.path.get(1) {
        None => given,
        Some(part) => match given {
            Value::Object(inner) if inner.len() == 1 => inner.get(part).ok_or_else(|| {
                refuse(format!(
                    "an order by a part of `{key}` that is not the grouped part `{part}`"
                ))
            })?,
            other => return Err(refuse(format!("`{key}` given {other}"))),
        },
    };
    direction_of(word, key).map(Some)
}

/// A dimension of a field grouped as a whole that an order recording shows (a SELECT, a text, a number).
fn scalar_kind_of(kind: &DimensionKind) -> bool {
    matches!(
        kind,
        DimensionKind::Select(_) | DimensionKind::Text | DimensionKind::Number
    )
}

/// An `orderBy` key that is a field of the object but is not grouped: the reference's sentence for a scalar and for the part of a
/// composite (`validate.order.notgrouped`, `validate.order.other.dim`, `who.company.linkedin.*`); anything else is refused by name.
fn not_grouped(
    field: &FieldMetadata,
    key: &str,
    given: &Value,
    found: &mut Findings,
) -> Result<(), Unsupported> {
    match given {
        Value::String(_)
            if is_direction(given)
                && matches!(
                    field.field_type,
                    FieldType::Text | FieldType::Number | FieldType::Select | FieldType::Rating
                ) =>
        {
            found.answer("order_not_grouped", vec![("field", key.to_owned())]);
            Ok(())
        }
        Value::Object(inner) if field.field_type.is_composite() && inner.len() == 1 => {
            let sub = composite_sub_fields(&field.field_type);
            match inner.iter().next() {
                Some((part, word)) if is_direction(word) && sub.iter().any(|s| s.name == part) => {
                    found.answer("order_not_grouped_part", vec![("field", part.clone())]);
                    Ok(())
                }
                _ => Err(refuse(format!(
                    "an order by `{key}` given {given}, which is not grouped (never recorded)"
                ))),
            }
        }
        _ => Err(refuse(format!(
            "an order by `{key}` given {given}, which is not a grouped field (the reference refuses it by a sentence of its own; none is recorded for this form)"
        ))),
    }
}

/// The keys of an `orderBy` argument over the grouped `dimensions`; `items` is the selection of the group (an aggregate is ordered by
/// only where it is selected). A key names one dimension; one that could be two (the same field grouped twice) is refused.
pub fn plan(
    object: &ObjectMetadata,
    dimensions: &[Dimension],
    value: Option<&Value>,
    items: &[GroupItem],
    found: &mut Findings,
) -> Result<Vec<GroupOrderKey>, Unsupported> {
    let entries: Vec<&Value> = match value {
        None | Some(Value::Null) => return Ok(Vec::new()),
        Some(Value::Array(list)) => list.iter().collect(),
        Some(single @ Value::Object(_)) => vec![single],
        Some(other) => return Err(refuse(format!("`orderBy: {other}`"))),
    };
    let mut keys = Vec::new();
    for entry in entries {
        let Value::Object(map) = entry else {
            return Err(refuse("an `orderBy` entry that is not an object"));
        };
        for (key, given) in map {
            if key == "aggregate" {
                let Value::Object(aggregates) = given else {
                    return Err(refuse(format!("`aggregate` given {given}")));
                };
                for (name, word) in aggregates {
                    let direction = direction_of(word, name)?;
                    let source = if name == "totalCount" {
                        OrderSource::Metric {
                            key: None,
                            metric: Metric::Total,
                        }
                    } else {
                        let selected = items.iter().find_map(|item| match item {
                            GroupItem::Metric { key, metric } if key == name => {
                                Some((key.clone(), metric.clone()))
                            }
                            _ => None,
                        });
                        match selected {
                            Some((key, metric)) => OrderSource::Metric {
                                key: Some(key),
                                metric,
                            },
                            // not selected: made for the order alone (recorded for `sum` and `avg` of an amount, `order.opp.agg.*`)
                            None => match metric_of(object, name)? {
                                Some(metric) => OrderSource::Metric {
                                    key: Some(name.clone()),
                                    metric,
                                },
                                None if !looks_like_aggregate(name) => {
                                    found.answer(
                                        "order_unknown_aggregate",
                                        vec![("field", name.clone())],
                                    );
                                    continue;
                                }
                                // a name with an aggregate's prefix: the reference's schema has such names for other fields, and what it
                                // answers to one it lacks is not recorded
                                None => {
                                    return Err(refuse(format!(
                                        "an order by `{name}`, which is no aggregate of `{}` but looks like one (never recorded)",
                                        object.name_plural
                                    )))
                                }
                            },
                        }
                    };
                    keys.push(GroupOrderKey { source, direction });
                }
                continue;
            }
            // a key that is no field of the object (a join column is none): `Cannot orderBy unknown field`
            let Some(field) = object.field_by_name(key) else {
                found.answer("order_unknown_field", vec![("field", key.clone())]);
                continue;
            };
            let candidates: Vec<(usize, &Dimension)> = dimensions
                .iter()
                .enumerate()
                .filter(|(_, dimension)| dimension.key == *key)
                .collect();
            if candidates.is_empty() {
                not_grouped(field, key, given, found)?;
                continue;
            }
            let many = candidates.len() > 1;
            let mut served = Vec::new();
            let mut answered = false;
            let mut why = None;
            for (at, dimension) in candidates {
                match dimension_word(dimension, key, given, found) {
                    Ok(Some(direction)) => served.push((at, direction)),
                    Ok(None) => answered = true,
                    Err(refusal) => {
                        why.get_or_insert(refusal);
                    }
                }
            }
            if answered {
                if many {
                    return Err(refuse(format!(
                        "an order by `{key}`, which could be more than one of the grouped dimensions: which the reference orders by is not recorded"
                    )));
                }
                continue;
            }
            match (served.as_slice(), why) {
                ([(at, direction)], _) => keys.push(GroupOrderKey {
                    source: OrderSource::Dimension(*at),
                    direction: *direction,
                }),
                ([], Some(refusal)) => return Err(refusal),
                _ => {
                    return Err(refuse(format!(
                        "an order by `{key}`, which could be more than one of the grouped dimensions: which the reference orders by is not recorded"
                    )))
                }
            }
        }
    }
    Ok(keys)
}

/// One value of an order key, made to be compared.
#[derive(Debug, Clone, PartialEq)]
pub enum Sortable {
    Null,
    Number(f64),
    /// A text by its collation key.
    Collated(Vec<u8>),
    /// A text by its bytes (the shown date of a `min` / `max`).
    Plain(String),
}

/// The sortable form of a dimension value of the given kind.
pub fn sortable_dimension(kind: &DimensionKind, value: &Value) -> Result<Sortable, Unsupported> {
    match (kind, value) {
        (_, Value::Null) => Ok(Sortable::Null),
        (DimensionKind::Select(options), Value::String(text)) => options
            .iter()
            .position(|option| option == text)
            .map(|place| Sortable::Number(place as f64))
            .ok_or_else(|| refuse(format!("the value {text:?} is no option of the field"))),
        (DimensionKind::Text, Value::String(text)) => crm_collate::sort_key(text)
            .map(Sortable::Collated)
            .map_err(|why| refuse(format!("a text that the collation does not cover: {why}"))),
        (DimensionKind::Number, Value::Number(n)) => n
            .as_f64()
            .map(Sortable::Number)
            .ok_or_else(|| refuse("a number that does not compare")),
        (DimensionKind::Bigint, Value::String(text)) => text
            .parse::<i64>()
            .map(|whole| Sortable::Number(whole as f64))
            .map_err(|_| refuse("a bigint that is not a whole number")),
        (DimensionKind::Date(date), Value::String(text)) if date.sorts_by_place() => date
            .place_of(text)
            .map(|place| Sortable::Number(place as f64))
            .ok_or_else(|| refuse(format!("the date name {text:?} has no place"))),
        // a bucket of a date is `YYYY-MM-DD`: the text order is the calendar order
        (DimensionKind::Date(_), Value::String(text)) => Ok(Sortable::Plain(text.clone())),
        (_, other) => Err(refuse(format!(
            "the value {other} of a dimension that is not ordered"
        ))),
    }
}

/// The sortable form of an aggregate value.
pub fn sortable_metric(value: &Value) -> Result<Sortable, Unsupported> {
    match value {
        Value::Null => Ok(Sortable::Null),
        Value::Number(n) => n
            .as_f64()
            .map(Sortable::Number)
            .ok_or_else(|| refuse("a number that does not compare")),
        Value::String(text) => Ok(Sortable::Plain(text.clone())),
        other => Err(refuse(format!(
            "an aggregate value {other} that is not ordered"
        ))),
    }
}

/// `a` against `b` by one key: the direction, with the null placement its word says.
pub fn compare(direction: Direction, a: &Sortable, b: &Sortable) -> Ordering {
    let ordering = match (a, b) {
        (Sortable::Null, Sortable::Null) => return Ordering::Equal,
        (Sortable::Null, _) => {
            return if direction.nulls_first() {
                Ordering::Less
            } else {
                Ordering::Greater
            }
        }
        (_, Sortable::Null) => {
            return if direction.nulls_first() {
                Ordering::Greater
            } else {
                Ordering::Less
            }
        }
        (Sortable::Number(x), Sortable::Number(y)) => x.partial_cmp(y).unwrap_or(Ordering::Equal),
        (Sortable::Collated(x), Sortable::Collated(y)) => x.cmp(y),
        (Sortable::Plain(x), Sortable::Plain(y)) => x.cmp(y),
        // two kinds in one key cannot happen for one dimension or one aggregate; they tell nothing apart
        _ => Ordering::Equal,
    };
    if direction.ascending() {
        ordering
    } else {
        ordering.reverse()
    }
}

/// `a` against `b` by every key in turn.
pub fn compare_all(keys: &[GroupOrderKey], a: &[Sortable], b: &[Sortable]) -> Ordering {
    for (key, (x, y)) in keys.iter().zip(a.iter().zip(b.iter())) {
        let ordering = compare(key.direction, x, y);
        if ordering != Ordering::Equal {
            return ordering;
        }
    }
    Ordering::Equal
}
