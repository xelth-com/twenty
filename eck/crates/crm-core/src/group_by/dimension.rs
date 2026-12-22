//! The dimension of a group-by (WP-070 stage 2a, item 16; `docs/upstream/15` rules 4 to 6 and decision 7): which fields and parts of
//! composite fields are grouped by, and the raw value the reference gives for what the store holds.
//!
//! The reference's `groupByDimensionValues` holds raw database values, not the list's: a MULTI_SELECT is the PostgreSQL array literal
//! `{A,B}`, a currency's `amountMicros` a decimal string, a NUMBER a JSON number, an ARRAY a list. Served only where the stored form
//! gives that value exactly:
//!
//! * a MULTI_SELECT only when every option is a bare word (no recording shows the quoting of any other);
//! * an `amountMicros` as a decimal string only when the stored number is an exact integer below 2^53;
//! * a list (ARRAY, MULTI_SELECT) only when no row holds null - the store keeps an empty list as null, so a null may be an empty
//!   list there, and which of the two a row is cannot be known (decision 7);
//! * not `addressLat` / `addressLng` (the reference's strings of a numeric of unknown scale), RICH_TEXT, RAW_JSON, FILES, `id`,
//!   `position` and the other fields the reference refuses by a sentence of its own.
//!
//! A text is as stored: `''` and null are kept apart by the store exactly where the reference keeps them apart (WP-052).

use serde_json::Value;
use uuid::Uuid;

use super::date::{self, DateDimension, Granularity};
use super::{at, unserved};
use crate::document::Data;
use crate::metadata::{FieldMetadata, FieldType, ObjectMetadata};
use crate::Unsupported;

/// The largest integer a JSON number (an IEEE double) holds exactly: 2^53.
const EXACT_INTEGER_MAX: i128 = 9_007_199_254_740_992;

/// What a group is grouped by.
#[derive(Debug, Clone, PartialEq)]
pub struct Dimension {
    /// The stored key of the field (`stage`, `amount`, `ownerId`): what the permissions name and the read projects.
    pub key: String,
    /// The path of the value below `data`: `[key]`, or `[key, part]` for a part of a composite field.
    pub path: Vec<String>,
    pub kind: DimensionKind,
}

#[derive(Debug, Clone, PartialEq)]
pub enum DimensionKind {
    /// A SELECT or RATING field: the option's value, a text, or null (rule 5). Holds the option values by position, the order of
    /// the groups (`docs/upstream/20`, E6). Empty for the `source` of an actor, whose order is not recorded.
    Select(Vec<String>),
    /// The join column of a many-to-one relation: the target's id, or null (section 3.2). Served only where every non-null value
    /// names a live record of `target`: what the reference's join answers for a missing or soft-deleted target is not recorded.
    ForeignKey {
        target: Uuid,
    },
    /// A TEXT, or a text part of a composite field: as stored.
    Text,
    /// A NUMBER: a JSON number.
    Number,
    Boolean,
    /// A UUID, or the `workspaceMemberId` of an actor.
    Uuid,
    /// An ARRAY: the list as stored.
    Array,
    /// A MULTI_SELECT: the array literal `{A,B}` of bare words.
    MultiSelect,
    /// A currency's `amountMicros`: a decimal string of an exact integer.
    Bigint,
    /// A DATE or DATE_TIME field cut by a granularity (stage 2b, `date.rs`): the bucket's text.
    Date(DateDimension),
}

impl DimensionKind {
    /// Whether the groups may be ordered by this dimension: the kinds an `orderBy` recording shows (text, SELECT by the
    /// position of its options, numbers, a bigint by value).
    pub fn orderable(&self) -> bool {
        match self {
            DimensionKind::Select(options) => !options.is_empty(),
            DimensionKind::Text | DimensionKind::Number | DimensionKind::Bigint => true,
            DimensionKind::Date(date) => date.granularity != Granularity::None,
            _ => false,
        }
    }

    fn is_list(&self) -> bool {
        matches!(self, DimensionKind::Array | DimensionKind::MultiSelect)
    }
}

/// The dimension kind of a field grouped as a whole (`{stage: true}`), if the field's type is one.
pub fn scalar_kind(field: &FieldMetadata) -> Option<DimensionKind> {
    Some(match field.field_type {
        FieldType::Select | FieldType::Rating => DimensionKind::Select(options_by_position(field)),
        FieldType::Text => DimensionKind::Text,
        FieldType::Number => DimensionKind::Number,
        FieldType::Boolean => DimensionKind::Boolean,
        FieldType::Uuid => DimensionKind::Uuid,
        FieldType::Array => DimensionKind::Array,
        FieldType::MultiSelect => DimensionKind::MultiSelect,
        _ => return None,
    })
}

fn options_by_position(field: &FieldMetadata) -> Vec<String> {
    let mut options: Vec<(f64, &str)> = field
        .options
        .as_ref()
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|o| Some((o.get("position")?.as_f64()?, o.get("value")?.as_str()?)))
        .collect();
    options.sort_by(|a, b| a.0.total_cmp(&b.0));
    options.into_iter().map(|(_, v)| v.to_owned()).collect()
}

/// The dimension kind of a part of a composite field, if the stored form gives the reference's value exactly.
pub fn part_kind(field_type: &FieldType, part: &str) -> Option<DimensionKind> {
    Some(match (field_type, part) {
        (FieldType::Currency, "amountMicros") => DimensionKind::Bigint,
        (FieldType::Currency, "currencyCode") => DimensionKind::Text,
        (FieldType::Actor, "source") => DimensionKind::Select(Vec::new()),
        (FieldType::Actor, "name") => DimensionKind::Text,
        (FieldType::Actor, "workspaceMemberId") => DimensionKind::Uuid,
        (
            FieldType::Address,
            "addressStreet1" | "addressStreet2" | "addressCity" | "addressPostcode"
            | "addressState" | "addressCountry",
        ) => DimensionKind::Text,
        (FieldType::Emails, "primaryEmail") => DimensionKind::Text,
        (FieldType::FullName, "firstName" | "lastName") => DimensionKind::Text,
        (FieldType::Links, "primaryLinkLabel" | "primaryLinkUrl") => DimensionKind::Text,
        (
            FieldType::Phones,
            "primaryPhoneNumber" | "primaryPhoneCountryCode" | "primaryPhoneCallingCode",
        ) => DimensionKind::Text,
        _ => return None,
    })
}

/// The dimension of a field of `object` given as `definition` (`true`, or `{part: true}` for a composite field), or why it is not
/// served. A SELECT given something else is for the caller to look at (the reference answers those).
pub fn of_field(
    object: &ObjectMetadata,
    key: &str,
    definition: &Value,
) -> Result<Dimension, String> {
    let Some(field) = object.field_by_name(key) else {
        return Err(format!("`{key}` is not a field"));
    };
    if key == "id" {
        return Err("`id`: the reference refuses it by a sentence of its own".into());
    }
    if let Some(kind) = scalar_kind(field) {
        if definition != &Value::Bool(true) {
            return Err(format!("`{key}` given {definition} (never recorded)"));
        }
        return Ok(Dimension {
            key: key.to_owned(),
            path: vec![key.to_owned()],
            kind,
        });
    }
    if field.field_type.is_composite() {
        let Value::Object(parts) = definition else {
            return Err(format!(
                "the composite field `{key}` given {definition} (the reference fails it)"
            ));
        };
        let mut entries = parts.iter();
        let (Some((part, Value::Bool(true))), None) = (entries.next(), entries.next()) else {
            return Err(format!(
                "`{key}` given {definition}: exactly one part, set to true, is served"
            ));
        };
        let Some(kind) = part_kind(&field.field_type, part) else {
            return Err(format!(
                "the part `{part}` of `{key}`: the stored form does not give the reference's value, or it is not recorded"
            ));
        };
        return Ok(Dimension {
            key: key.to_owned(),
            path: vec![key.to_owned(), part.clone()],
            kind,
        });
    }
    Err(format!(
        "the field `{key}` of type {:?} (not a served dimension)",
        field.field_type
    ))
}

/// A word that PostgreSQL writes in an array literal without quotes: an ASCII letter or underscore, then letters, digits and
/// underscores, and not `NULL` in any case.
fn bare_word(text: &str) -> bool {
    let mut chars = text.chars();
    matches!(chars.next(), Some(c) if c.is_ascii_alphabetic() || c == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
        && !text.eq_ignore_ascii_case("null")
}

/// The dimension value of a stored row (decision 7): what the reference's raw value is, made from the stored one, or a refusal by
/// name where the stored form cannot give it.
pub fn dimension_value(dimension: &Dimension, row: &Data) -> Result<Value, Unsupported> {
    let stored = at(row, &dimension.path).filter(|value| !value.is_null());
    let name = dimension.path.join(".");
    let refuse = |why: String| unserved("value", format!("a stored value of `{name}`: {why}"));
    let Some(stored) = stored else {
        if dimension.kind.is_list() {
            return Err(refuse(
                "null - the store keeps an empty list as null, so a null may be an empty list in the reference, and which cannot be known".into(),
            ));
        }
        return Ok(Value::Null);
    };
    match (&dimension.kind, stored) {
        (
            DimensionKind::Select(_)
            | DimensionKind::Text
            | DimensionKind::Uuid
            | DimensionKind::ForeignKey { .. },
            Value::String(_),
        )
        | (DimensionKind::Number, Value::Number(_))
        | (DimensionKind::Boolean, Value::Bool(_)) => Ok(stored.clone()),
        (DimensionKind::Bigint, Value::Number(n)) => {
            let whole = super::metrics::whole_below_2_53(n).ok_or_else(|| {
                refuse(format!(
                    "{n} is not a whole number below 2^53: its raw decimal form in the reference is not known"
                ))
            })?;
            debug_assert!(whole.abs() < EXACT_INTEGER_MAX);
            Ok(Value::String(whole.to_string()))
        }
        (DimensionKind::Array, Value::Array(items)) => {
            if items.is_empty() || items.iter().any(|item| !item.is_string()) {
                return Err(refuse(
                    "an empty list, or one with an item that is not a text".into(),
                ));
            }
            Ok(stored.clone())
        }
        (DimensionKind::MultiSelect, Value::Array(items)) => {
            let mut words = Vec::with_capacity(items.len());
            for item in items {
                match item {
                    Value::String(text) if bare_word(text) => words.push(text.as_str()),
                    other => {
                        return Err(refuse(format!(
                            "the option {other} is not a bare word: no recording shows how PostgreSQL quotes it in an array literal"
                        )))
                    }
                }
            }
            if words.is_empty() {
                return Err(refuse("an empty list".into()));
            }
            Ok(Value::String(format!("{{{}}}", words.join(","))))
        }
        (DimensionKind::Date(dimension), Value::String(text)) => date::bucket(dimension, text)
            .map(Value::String)
            .map_err(|why| unserved("date", format!("a stored value of `{name}`: {why}"))),
        (_, other) => Err(refuse(format!(
            "{other} is not of the form the dimension's type is stored in"
        ))),
    }
}
