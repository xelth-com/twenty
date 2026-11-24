//! The aggregates of a group (WP-070 stage 2a, item 18; `docs/upstream/15` rule 28 and section 3.9): which selected name is which
//! aggregate, and its value over the rows of one group - made in Rust from the one read, in exact arithmetic.
//!
//! Served: `totalCount`; the count and percentage family and `countUniqueValues` of every field whose emptiness the store tells as
//! Postgres does (`aggregate::parse`: a list or JSON field is refused, because an empty list is stored as null); `sum` and `avg` of a
//! NUMBER or a currency's `amountMicros`, `min` and `max` of those, of a DATE and of a DATE_TIME; `min`, `max` and `avg` of a RATING
//! (the number of its option: `RATING_4` is 4; null where no row has one - `aggs.field.eckProbes.FRating`, `aggs.field.pets.SoundSwag`).
//! `sum` and `avg` are served only where their value cannot depend on the order of addition or on a value rounded at the import:
//! every value a whole number strictly below 2^53 in absolute value, and the values together strictly below 2^53 (stage 1b item 10);
//! an `avg` of a currency or of a rating is a decimal division in the reference, served only where the quotient is a terminating
//! decimal (then it is exact there, and the double nearest to it is the double our division gives).

use std::collections::HashSet;

use serde_json::{Number, Value};

use super::{at, unserved};
use crate::aggregate::{self, Aggregate};
use crate::document::{datetime_to_shown, Data};
use crate::metadata::{FieldType, ObjectMetadata};
use crate::Unsupported;

/// The largest integer a JSON number (an IEEE double) holds exactly: 2^53.
const EXACT_INTEGER_MAX: i128 = 9_007_199_254_740_992;

/// `sum<Field>` of a NUMBER or `sum<Field>AmountMicros` of a CURRENCY: the field and the path of its value below `data`.
#[derive(Debug, Clone, PartialEq)]
pub struct SumOf {
    /// The field, for messages and permissions.
    pub field: String,
    /// The path of the summed value below `data`.
    pub path: Vec<String>,
}

/// What an extreme (`min` / `max`) reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExtremeKind {
    /// A NUMBER, or a currency's `amountMicros`: a JSON number.
    Number,
    /// A DATE: its stored `YYYY-MM-DD`.
    Date,
    /// A DATE_TIME: shown to the millisecond.
    DateTime,
    /// A RATING: the number of its option.
    Rating,
}

/// One aggregate of a group.
#[derive(Debug, Clone, PartialEq)]
pub enum Metric {
    /// The number of rows of the group.
    Total,
    Sum(SumOf),
    Avg(SumOf),
    /// `avg` of a RATING: the mean of the numbers of its options.
    AvgRating(SumOf),
    /// The count and percentage family and `countUniqueValues` (and no other operation of `aggregate::parse` is made here).
    Counted(Aggregate),
    Extreme {
        of: SumOf,
        max: bool,
        kind: ExtremeKind,
    },
}

impl Metric {
    /// The stored keys (first path segments) the metric reads.
    pub fn keys(&self) -> Vec<String> {
        match self {
            Metric::Total => Vec::new(),
            Metric::Sum(of)
            | Metric::Avg(of)
            | Metric::AvgRating(of)
            | Metric::Extreme { of, .. } => of.path.first().cloned().into_iter().collect(),
            Metric::Counted(aggregate) => aggregate
                .columns
                .iter()
                .filter_map(|column| column.first().cloned())
                .collect(),
        }
    }
}

fn capitalize(name: &str) -> String {
    let mut chars = name.chars();
    match chars.next() {
        Some(first) => format!("{}{}", first.to_uppercase(), chars.as_str()),
        None => String::new(),
    }
}

/// The field a `sum` / `avg` / `min` / `max` name stands for, and what it reads: `<Field>` of a NUMBER, RATING, DATE or DATE_TIME,
/// `<Field>AmountMicros` of a CURRENCY.
fn operand<'o>(
    object: &'o ObjectMetadata,
    rest: &str,
) -> Option<(&'o crate::metadata::FieldMetadata, SumOf)> {
    object
        .fields
        .iter()
        .filter(|field| field.is_active)
        .find_map(|field| {
            let currency = field.field_type == FieldType::Currency;
            let matches = if currency {
                format!("{}AmountMicros", capitalize(&field.name)) == rest
            } else {
                capitalize(&field.name) == rest
            };
            if !matches {
                return None;
            }
            let path = if currency {
                vec![field.name.clone(), "amountMicros".to_owned()]
            } else {
                vec![field.name.clone()]
            };
            Some((
                field,
                SumOf {
                    field: field.name.clone(),
                    path,
                },
            ))
        })
}

/// The aggregate a selected name stands for: `Ok(None)` for a name the reference does not know (it answers `null`, rule 2);
/// a refusal by name for an aggregate it knows and this engine does not serve.
pub fn metric_of(object: &ObjectMetadata, name: &str) -> Result<Option<Metric>, Unsupported> {
    if name == "totalCount" {
        return Ok(Some(Metric::Total));
    }
    for prefix in ["sum", "avg", "min", "max"] {
        let Some(rest) = name.strip_prefix(prefix) else {
            continue;
        };
        let Some((field, of)) = operand(object, rest) else {
            continue;
        };
        let max = prefix == "max";
        let metric = match (prefix, &field.field_type) {
            ("sum", FieldType::Number | FieldType::Currency) => Metric::Sum(of),
            ("avg", FieldType::Number | FieldType::Currency) => Metric::Avg(of),
            ("avg", FieldType::Rating) => Metric::AvgRating(of),
            ("min" | "max", FieldType::Rating) => Metric::Extreme {
                of,
                max,
                kind: ExtremeKind::Rating,
            },
            ("min" | "max", FieldType::Number | FieldType::Currency) => Metric::Extreme {
                of,
                max,
                kind: ExtremeKind::Number,
            },
            ("min" | "max", FieldType::Date) => Metric::Extreme {
                of,
                max,
                kind: ExtremeKind::Date,
            },
            ("min" | "max", FieldType::DateTime) => Metric::Extreme {
                of,
                max,
                kind: ExtremeKind::DateTime,
            },
            _ => continue,
        };
        return Ok(Some(metric));
    }
    match aggregate::parse(object, name) {
        // the import read a date-time through the API, which shows it to the millisecond: two values the reference tells apart by their
        // microseconds may be one here, so a count of distinct date-times is not ours to give (aggs.field.eckProbes.FDateTime: 4 against 3)
        Ok(aggregate)
            if aggregate.op == aggregate::AggregateOp::CountUniqueValues
                && object.field_by_name(&aggregate.field).is_some_and(|field| {
                    matches!(field.field_type, FieldType::DateTime)
                }) =>
        {
            Err(unserved(
                "aggregate",
                format!(
                    "`{name}` of `{}`: the store holds date-times to the millisecond (the import read them through the API), the reference counts distinct microseconds",
                    object.name_plural
                ),
            ))
        }
        Ok(aggregate) => Ok(Some(Metric::Counted(aggregate))),
        Err(refusal) if aggregate::in_reference_schema(object, name) => {
            Err(unserved("aggregate", refusal.0))
        }
        Err(_) => Ok(None),
    }
}

/// Whether a stored value counts as a value of an aggregated column: not null, and not an empty text.
fn has_value(value: Option<&Value>) -> bool {
    !matches!(value, None | Some(Value::Null)) && value != Some(&Value::String(String::new()))
}

/// The values of `of` in `rows` as whole numbers, with their total and their count (stage 1b item 10): each strictly below 2^53 in
/// absolute value and the values together too, else refused by name as `group-by (aggregate)`.
fn exact_values(rows: &[Data], of: &SumOf, what: &str) -> Result<(i128, i128), Unsupported> {
    let refuse = |why: String| unserved("aggregate", format!("`{what}` of `{}`: {why}", of.field));
    let mut total: i128 = 0;
    let mut magnitude: i128 = 0;
    let mut count: i128 = 0;
    for row in rows {
        let Some(value) = at(row, &of.path).filter(|v| !v.is_null()) else {
            continue;
        };
        let Value::Number(n) = value else {
            return Err(refuse("a stored value that is not a number".into()));
        };
        let whole = whole_below_2_53(n).ok_or_else(|| {
            refuse(format!(
                "the stored value {n} is not a whole number below 2^53 (the import may have rounded it)"
            ))
        })?;
        total += whole;
        magnitude += whole.abs();
        count += 1;
        if magnitude >= EXACT_INTEGER_MAX {
            return Err(refuse(
                "the values added are together beyond 2^53: the reference's double may round, and in an order of its own".into(),
            ));
        }
    }
    Ok((total, count))
}

/// A JSON number that is a whole number strictly below 2^53 in absolute value.
pub(super) fn whole_below_2_53(n: &Number) -> Option<i128> {
    let whole: i128 = if let Some(i) = n.as_i64() {
        i128::from(i)
    } else if let Some(u) = n.as_u64() {
        i128::from(u)
    } else {
        match n.as_f64() {
            Some(f) if f.fract() == 0.0 && f.abs() < EXACT_INTEGER_MAX as f64 => f as i128,
            _ => return None,
        }
    };
    (whole.abs() < EXACT_INTEGER_MAX).then_some(whole)
}

/// `sum` over a group (decision 9, stage 1b item 10): made in whole numbers and converted once. An all-null group answers null
/// (section 3.9).
pub fn sum(rows: &[Data], of: &SumOf) -> Result<Value, Unsupported> {
    let (total, count) = exact_values(rows, of, "sum")?;
    if count == 0 {
        return Ok(Value::Null);
    }
    let total = i64::try_from(total).map_err(|_| {
        unserved(
            "aggregate",
            format!("`sum` of `{}`: a sum outside 64 bits", of.field),
        )
    })?;
    Ok(Value::from(total))
}

/// A double as JSON shows a JavaScript number: a whole one without a fraction.
fn number_of(value: f64) -> Result<Value, Unsupported> {
    if value.fract() == 0.0 && value.abs() < 9.0e15 {
        return Ok(Value::from(value as i64));
    }
    Number::from_f64(value)
        .map(Value::Number)
        .ok_or_else(|| unserved("aggregate", "a result that is not a number"))
}

/// Whether `total / count` is a terminating decimal: the reduced denominator has no prime factor but 2 and 5.
fn terminating(total: i128, count: i128) -> bool {
    let (mut a, mut b) = (total.abs(), count);
    while b != 0 {
        (a, b) = (b, a % b);
    }
    let mut denominator = if a == 0 { count } else { count / a };
    for factor in [2, 5] {
        while denominator % factor == 0 {
            denominator /= factor;
        }
    }
    denominator == 1
}

/// The mean of `total` over `count` as the reference gives it. A NUMBER is averaged in doubles there: the exact total over the count,
/// one division. A currency's `amountMicros` and a rating's number are decimals: served only where the quotient is a terminating
/// decimal, which the decimal division of the reference gives exactly and the double nearest to it is our division's.
fn mean(
    total: i128,
    count: i128,
    decimal: bool,
    field: &str,
    what: &str,
) -> Result<Value, Unsupported> {
    if count == 0 {
        return Ok(Value::Null);
    }
    if decimal && !terminating(total, count) {
        return Err(unserved(
            "aggregate",
            format!(
                "`{what}` of `{field}`: the reference divides decimals, so the last digit of a quotient that does not terminate is not ours to guess"
            ),
        ));
    }
    number_of(total as f64 / count as f64)
}

/// `avg` over a group under the same exactness rule as `sum`.
fn avg(rows: &[Data], of: &SumOf) -> Result<Value, Unsupported> {
    let (total, count) = exact_values(rows, of, "avg")?;
    mean(total, count, of.path.len() > 1, &of.field, "avg")
}

/// The number of a rating option: `RATING_4` is 4.
fn rating_number(value: &Value) -> Option<i128> {
    value
        .as_str()
        .and_then(|text| text.strip_prefix("RATING_"))
        .filter(|digits| !digits.is_empty() && digits.chars().all(|c| c.is_ascii_digit()))
        .and_then(|digits| digits.parse().ok())
}

/// The numbers of the rating options of `rows`, null ones left out.
fn rating_numbers(rows: &[Data], of: &SumOf, what: &str) -> Result<Vec<i128>, Unsupported> {
    let mut out = Vec::new();
    for row in rows {
        let Some(value) = at(row, &of.path).filter(|v| !v.is_null()) else {
            continue;
        };
        out.push(rating_number(value).ok_or_else(|| {
            unserved(
                "aggregate",
                format!(
                    "`{what}` of `{}`: the stored value {value} is no rating option",
                    of.field
                ),
            )
        })?);
    }
    Ok(out)
}

/// `min` / `max` over a group: null where no row has a value.
fn extreme(rows: &[Data], of: &SumOf, max: bool, kind: ExtremeKind) -> Result<Value, Unsupported> {
    let refuse = |why: String| {
        unserved(
            "aggregate",
            format!(
                "`{}` of `{}`: {why}",
                if max { "max" } else { "min" },
                of.field
            ),
        )
    };
    match kind {
        ExtremeKind::Number => {
            let mut best: Option<(f64, Value)> = None;
            for row in rows {
                let Some(value) = at(row, &of.path).filter(|v| !v.is_null()) else {
                    continue;
                };
                let Value::Number(n) = value else {
                    return Err(refuse("a stored value that is not a number".into()));
                };
                let (key, shown) = if of.path.len() > 1 {
                    let whole = whole_below_2_53(n).ok_or_else(|| {
                        refuse(format!(
                            "the stored value {n} is not a whole number below 2^53"
                        ))
                    })?;
                    (whole as f64, Value::from(whole as i64))
                } else {
                    let f = n
                        .as_f64()
                        .ok_or_else(|| refuse("a number that does not compare".into()))?;
                    (f, value.clone())
                };
                let better = match &best {
                    None => true,
                    Some((current, _)) => (max && key > *current) || (!max && key < *current),
                };
                if better {
                    best = Some((key, shown));
                }
            }
            Ok(best.map_or(Value::Null, |(_, shown)| shown))
        }
        ExtremeKind::Rating => {
            let numbers = rating_numbers(rows, of, if max { "max" } else { "min" })?;
            let best = if max {
                numbers.iter().max()
            } else {
                numbers.iter().min()
            };
            Ok(best.map_or(Value::Null, |n| Value::from(*n as i64)))
        }
        ExtremeKind::Date | ExtremeKind::DateTime => {
            let mut best: Option<&str> = None;
            for row in rows {
                let Some(value) = at(row, &of.path).filter(|v| !v.is_null()) else {
                    continue;
                };
                let Value::String(text) = value else {
                    return Err(refuse("a stored value that is not a text".into()));
                };
                if best.is_none_or(|current| {
                    (max && text.as_str() > current) || (!max && text.as_str() < current)
                }) {
                    best = Some(text.as_str());
                }
            }
            Ok(best.map_or(Value::Null, |text| {
                if kind == ExtremeKind::DateTime {
                    Value::String(datetime_to_shown(text))
                } else {
                    Value::String(text.to_owned())
                }
            }))
        }
    }
}

/// A value as one entry of a set of distinct values: a number by its double, anything else by its JSON text.
fn distinct_key(value: &Value) -> String {
    match value {
        Value::Number(n) => n
            .as_f64()
            .map_or_else(|| value.to_string(), |f| format!("n{f}")),
        other => other.to_string(),
    }
}

/// The count and percentage family and `countUniqueValues` over a group (`aggregate::Aggregate`'s own rule: a row is empty when every
/// column of the field is null or an empty text).
fn counted(rows: &[Data], aggregate: &Aggregate) -> Result<Value, Unsupported> {
    use aggregate::AggregateOp;
    let total = rows.len() as u64;
    let present = |row: &Data| {
        aggregate
            .columns
            .iter()
            .any(|column| has_value(at(row, column)))
    };
    match aggregate.op {
        AggregateOp::CountUniqueValues => {
            let Some(column) = aggregate.columns.first() else {
                return Err(unserved("aggregate", "a field with no column"));
            };
            let distinct: HashSet<String> = rows
                .iter()
                .filter_map(|row| at(row, column).filter(|v| has_value(Some(*v))))
                .map(distinct_key)
                .collect();
            Ok(Value::from(distinct.len() as u64))
        }
        AggregateOp::Min | AggregateOp::Max => Err(unserved(
            "aggregate",
            format!(
                "`min` / `max` of `{}` is planned as an extreme",
                aggregate.field
            ),
        )),
        _ => {
            let non_empty = rows.iter().filter(|row| present(row)).count() as u64;
            Ok(aggregate
                .from_counts(total, non_empty)
                .unwrap_or(Value::Null))
        }
    }
}

/// The value of `metric` over the rows of one group.
pub fn metric_value(metric: &Metric, rows: &[Data]) -> Result<Value, Unsupported> {
    match metric {
        Metric::Total => Ok(Value::from(rows.len() as u64)),
        Metric::Sum(of) => sum(rows, of),
        Metric::Avg(of) => avg(rows, of),
        Metric::AvgRating(of) => {
            let numbers = rating_numbers(rows, of, "avg")?;
            mean(
                numbers.iter().sum(),
                numbers.len() as i128,
                true,
                &of.field,
                "avg",
            )
        }
        Metric::Counted(aggregate) => counted(rows, aggregate),
        Metric::Extreme { of, max, kind } => extreme(rows, of, *max, *kind),
    }
}
