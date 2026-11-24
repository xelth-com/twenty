//! The order of the groups (WP-070 stage 2a, item 17; `docs/upstream/15` rules 15 to 19, decision 3): `orderBy` on the dimension and on
//! an aggregate, with the direction words and the place they give the null group, and the cut that the order now decides.
//!
//! `orderBy` is a list of objects (an object alone is a list of one); each object is applied key by key, in the order it holds them,
//! and the entries one after the other. A key is the grouped dimension (`{stage: Dir}`, `{amount: {amountMicros: Dir}}`) or
//! `aggregate: {<name>: Dir}`. The text of a SELECT, a TEXT and a part of a composite is ordered by the reference's collation
//! (`crm-collate`, as `order::sort_by_text` does), a number numerically, a bigint by value; the null group goes first or last as the
//! word says, descending is the exact reverse of ascending. Ties are left to the reference's hash order: they are not contract.
//!
//! Served only where a recording shows the order or where nothing about it can differ: a dimension of another kind (a Boolean, a UUID,
//! a list, a join column - the reference refuses that one by a sentence), a word that is no direction, an unknown key, and an aggregate
//! that is not selected (its field's permission is not looked at for an order key, and what the reference does there is not recorded)
//! are refused by name. `totalCount` needs no field and can always be ordered by.

use std::cmp::Ordering;

use serde_json::Value;

use super::dimension::Dimension;
use super::metrics::Metric;
use super::{unserved, GroupItem};
use crate::order::Direction;
use crate::Unsupported;

/// What one key of the order reads in a group.
#[derive(Debug, Clone, PartialEq)]
pub enum OrderSource {
    /// The dimension value.
    Dimension,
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

/// The keys of an `orderBy` argument over the grouped `dimension`; `items` is the selection of the group (an aggregate is ordered by
/// only where it is selected).
pub fn plan(
    dimension: &Dimension,
    value: Option<&Value>,
    items: &[GroupItem],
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
                        let Some((key, metric)) = selected else {
                            return Err(refuse(format!(
                                "an order by `{name}`, which is not selected (or is no aggregate): only a selected aggregate and totalCount are ordered by"
                            )));
                        };
                        OrderSource::Metric {
                            key: Some(key),
                            metric,
                        }
                    };
                    keys.push(GroupOrderKey { source, direction });
                }
                continue;
            }
            if *key != dimension.key {
                return Err(refuse(format!(
                    "an order by `{key}`, which is not the grouped field (the reference refuses it by a sentence of its own)"
                )));
            }
            if !dimension.kind.orderable() {
                return Err(refuse(format!(
                    "an order by `{key}`: no recording shows the order of this kind of dimension"
                )));
            }
            let word = match dimension.path.get(1) {
                None => given,
                Some(part) => match given {
                    Value::Object(inner) if inner.len() == 1 => {
                        inner.get(part).ok_or_else(|| {
                            refuse(format!("an order by a part of `{key}` that is not the grouped part `{part}`"))
                        })?
                    }
                    other => return Err(refuse(format!("`{key}` given {other}"))),
                },
            };
            keys.push(GroupOrderKey {
                source: OrderSource::Dimension,
                direction: direction_of(word, key)?,
            });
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
pub fn sortable_dimension(
    kind: &super::dimension::DimensionKind,
    value: &Value,
) -> Result<Sortable, Unsupported> {
    use super::dimension::DimensionKind;
    match (kind, value) {
        (_, Value::Null) => Ok(Sortable::Null),
        (DimensionKind::Select | DimensionKind::Text, Value::String(text)) => {
            crm_collate::sort_key(text)
                .map(Sortable::Collated)
                .map_err(|why| refuse(format!("a text that the collation does not cover: {why}")))
        }
        (DimensionKind::Number, Value::Number(n)) => n
            .as_f64()
            .map(Sortable::Number)
            .ok_or_else(|| refuse("a number that does not compare")),
        (DimensionKind::Bigint, Value::String(text)) => text
            .parse::<i64>()
            .map(|whole| Sortable::Number(whole as f64))
            .map_err(|_| refuse("a bigint that is not a whole number")),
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
