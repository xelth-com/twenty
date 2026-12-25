//! The stored document (WP-031): the one canonical form in which a record
//! is kept in `crm_record.data`, and the rules that turn that form into
//! what Twenty's API shows.

use serde_json::Value;

mod datetime;
mod error;
#[cfg(test)]
mod tests;

use datetime::is_calendar_date;
pub use datetime::{datetime_to_shown, datetime_to_stored};
pub use error::ShapeError;

use crate::metadata::{
    composite_sub_fields, join_column_name, FieldMetadata, FieldType, ObjectMetadata, RelationType,
};

/// A record's `data`: what `canonicalize` returns and `present` takes.
pub type Data = serde_json::Map<String, serde_json::Value>;

/// The kind of key a field has in `data`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyKind {
    /// The field's own name, holding one scalar value.
    Scalar,
    /// The field's own name, holding an object with one key per part.
    Composite,
    /// A join column's name, holding a relation id.
    Join,
}

pub struct KeyEntry<'a> {
    pub key: String,
    pub field: &'a FieldMetadata,
    pub kind: KeyKind,
}

/// Which key, if any, a field contributes to `data`, following the model's
/// own join-column rule: a morph-relation head has none, a one-to-many
/// relation has none, `TsVector` and unknown types have none.
fn field_key_kind(field: &FieldMetadata) -> Option<KeyKind> {
    if field.field_type.is_relation() {
        if field.is_morph_head() {
            return None;
        }
        let many_to_one = matches!(
            &field.relation,
            Some(relation) if relation.relation_type == Some(RelationType::ManyToOne)
        );
        if many_to_one {
            Some(KeyKind::Join)
        } else {
            None
        }
    } else if field.field_type.is_composite() {
        Some(KeyKind::Composite)
    } else {
        match field.field_type {
            FieldType::TsVector | FieldType::Unknown(_) => None,
            _ => Some(KeyKind::Scalar),
        }
    }
}

/// The keyed fields of an object, in the order of `object.fields`.
pub fn key_entries(object: &ObjectMetadata) -> Vec<KeyEntry<'_>> {
    let mut entries = Vec::new();
    for field in &object.fields {
        if let Some(kind) = field_key_kind(field) {
            let key = match kind {
                KeyKind::Join => join_column_name(&field.name),
                _ => field.name.clone(),
            };
            entries.push(KeyEntry { key, field, kind });
        }
    }
    entries
}

/// Where a unique field holds the value no other record may have; `None` for a type whose index is not known.
pub fn unique_path(field: &FieldMetadata) -> Option<Vec<&str>> {
    let name = field.name.as_str();
    match field.field_type {
        FieldType::Emails => Some(vec![name, "primaryEmail"]),
        FieldType::Links => Some(vec![name, "primaryLinkUrl"]),
        FieldType::Text => Some(vec![name]),
        _ => None,
    }
}

/// The keys of `data` for this object, in the order of `object.fields`.
pub fn stored_keys(object: &ObjectMetadata) -> Vec<String> {
    key_entries(object)
        .into_iter()
        .map(|entry| entry.key)
        .collect()
}

/// Every key present, every value null; a composite is an object with
/// every part null.
pub fn empty_document(object: &ObjectMetadata) -> Data {
    let mut data = Data::new();
    for entry in key_entries(object) {
        let value = match entry.kind {
            KeyKind::Join | KeyKind::Scalar => Value::Null,
            KeyKind::Composite => Value::Object(
                composite_sub_fields(&entry.field.field_type)
                    .iter()
                    .map(|sub| (sub.name.to_string(), Value::Null))
                    .collect::<Data>(),
            ),
        };
        data.insert(entry.key, value);
    }
    data
}

/// Any acceptable document -> the canonical one. Idempotent.
pub fn canonicalize(object: &ObjectMetadata, input: &Data) -> Result<Data, ShapeError> {
    let entries = key_entries(object);

    // 1. Unknown keys and parts are reported before any value error.
    for (key, value) in input {
        let Some(entry) = entries.iter().find(|entry| entry.key == key.as_str()) else {
            return Err(ShapeError::UnknownKey { key: key.clone() });
        };
        if entry.kind == KeyKind::Composite {
            if let Value::Object(parts) = value {
                let sub_fields = composite_sub_fields(&entry.field.field_type);
                for part in parts.keys() {
                    if !sub_fields.iter().any(|sub| sub.name == part.as_str()) {
                        return Err(ShapeError::UnknownPart {
                            key: key.clone(),
                            part: part.clone(),
                        });
                    }
                }
            }
        }
    }

    // 2. Build the canonical document in the order of `object.fields`.
    let mut out = Data::new();
    for entry in &entries {
        let value = input.get(&entry.key);
        let canonical = match entry.kind {
            KeyKind::Join => canonical_uuid_value(&entry.key, value)?,
            KeyKind::Scalar => canonical_scalar(&entry.field.field_type, &entry.key, value)?,
            KeyKind::Composite => canonical_composite(entry.field, value)?,
        };
        out.insert(entry.key.clone(), canonical);
    }
    Ok(out)
}

fn canonical_uuid_value(path: &str, value: Option<&Value>) -> Result<Value, ShapeError> {
    match value {
        None | Some(Value::Null) => Ok(Value::Null),
        Some(Value::String(text)) => match canonical_uuid(text) {
            Some(uuid) => Ok(Value::String(uuid)),
            None => Err(ShapeError::BadUuid {
                path: path.to_string(),
            }),
        },
        Some(_) => Err(ShapeError::WrongType {
            path: path.to_string(),
            expected: "string",
        }),
    }
}

fn canonical_scalar(
    field_type: &FieldType,
    path: &str,
    value: Option<&Value>,
) -> Result<Value, ShapeError> {
    let value = match value {
        None | Some(Value::Null) => return Ok(Value::Null),
        Some(value) => value,
    };
    let wrong_type = |expected: &'static str| ShapeError::WrongType {
        path: path.to_string(),
        expected,
    };
    match field_type {
        FieldType::Text => match value {
            Value::String(text) => Ok(Value::String(text.clone())),
            _ => Err(wrong_type("string")),
        },
        FieldType::Select | FieldType::Rating => match value {
            Value::String(text) => Ok(Value::String(text.clone())),
            _ => Err(wrong_type("string")),
        },
        FieldType::Number | FieldType::Position => match value {
            Value::Number(number) => Ok(Value::Number(number.clone())),
            _ => Err(wrong_type("number")),
        },
        // The API shows a `NUMERIC` as a string (`"0"`): a decimal-number
        // string is kept as that string, a number as given.
        FieldType::Numeric => match value {
            Value::Number(number) => Ok(Value::Number(number.clone())),
            Value::String(text) if is_decimal_string(text) => Ok(Value::String(text.clone())),
            _ => Err(wrong_type("number or decimal string")),
        },
        FieldType::Boolean => match value {
            Value::Bool(flag) => Ok(Value::Bool(*flag)),
            _ => Err(wrong_type("boolean")),
        },
        FieldType::Array | FieldType::MultiSelect => match value {
            Value::Array(items) if items.iter().all(Value::is_string) => {
                if items.is_empty() {
                    Ok(Value::Null)
                } else {
                    Ok(Value::Array(items.clone()))
                }
            }
            _ => Err(wrong_type("array of strings")),
        },
        // No emptiness rule for these two: `{}` and `[]` are what a row can
        // hold and what the API then shows. "Empty is null" is a rule for a
        // client's input (the write layer), not for the stored form.
        FieldType::RawJson => match value {
            Value::Object(map) => Ok(Value::Object(map.clone())),
            Value::Array(items) => Ok(Value::Array(items.clone())),
            _ => Err(wrong_type("object or array")),
        },
        FieldType::Files => match value {
            Value::Array(items) => Ok(Value::Array(items.clone())),
            _ => Err(wrong_type("array")),
        },
        FieldType::Date => match value {
            Value::String(text) => {
                if is_calendar_date(text) {
                    Ok(Value::String(text.clone()))
                } else {
                    Err(ShapeError::BadDate {
                        path: path.to_string(),
                    })
                }
            }
            _ => Err(wrong_type("string")),
        },
        FieldType::DateTime => match value {
            Value::String(text) => match datetime_to_stored(text) {
                Some(stored) => Ok(Value::String(stored)),
                None => Err(ShapeError::BadDateTime {
                    path: path.to_string(),
                }),
            },
            _ => Err(wrong_type("string")),
        },
        FieldType::Uuid => canonical_uuid_value(path, Some(value)),
        // No other type has a scalar key; a null is the honest answer.
        _ => Ok(Value::Null),
    }
}

/// An optional sign, digits, an optional fraction of digits; no exponent, no
/// spaces.
fn is_decimal_string(text: &str) -> bool {
    let digits = text.strip_prefix(['+', '-']).unwrap_or(text);
    let (whole, fraction) = match digits.split_once('.') {
        Some((whole, fraction)) => (whole, Some(fraction)),
        None => (digits, None),
    };
    let all_digits = |part: &str| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit());
    all_digits(whole) && fraction.is_none_or(all_digits)
}

fn canonical_composite(field: &FieldMetadata, value: Option<&Value>) -> Result<Value, ShapeError> {
    let parts = match value {
        None | Some(Value::Null) => None,
        Some(Value::Object(parts)) => Some(parts),
        Some(_) => {
            return Err(ShapeError::WrongType {
                path: field.name.clone(),
                expected: "object",
            })
        }
    };
    let mut out = Data::new();
    for sub in composite_sub_fields(&field.field_type) {
        let canonical = match parts.and_then(|parts| parts.get(sub.name)) {
            None | Some(Value::Null) => Value::Null,
            Some(value) => canonical_part(&field.name, sub.name, value)?,
        };
        out.insert(sub.name.to_string(), canonical);
    }
    Ok(Value::Object(out))
}

/// How a composite part is validated: from its name alone, never from the
/// model's `SubField::kind`, which is not faithful to the reference.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PartKind {
    /// A JSON string; the empty string is kept (WP-031, fourth amendment).
    Text,
    /// A JSON number, kept exactly as given.
    Number,
    /// An array whose items are not inspected; the empty array becomes null.
    List,
    /// A UUID string, stored lower-case.
    Uuid,
    /// A JSON object; no emptiness rule.
    Object,
    /// Files of a rich text: a list kept as given, the empty one too.
    Files,
}

fn part_kind(part: &str) -> PartKind {
    match part {
        "amountMicros" | "addressLat" | "addressLng" => PartKind::Number,
        "additionalEmails" | "additionalPhones" | "secondaryLinks" => PartKind::List,
        "workspaceMemberId" => PartKind::Uuid,
        "context" | "categories" => PartKind::Object,
        "files" => PartKind::Files,
        _ => PartKind::Text,
    }
}

fn canonical_part(field_name: &str, part: &str, value: &Value) -> Result<Value, ShapeError> {
    let path = format!("{}.{}", field_name, part);
    match part_kind(part) {
        PartKind::Text => match value {
            Value::String(text) => Ok(Value::String(text.clone())),
            _ => Err(ShapeError::WrongType {
                path,
                expected: "string",
            }),
        },
        PartKind::Number => match value {
            Value::Number(number) => Ok(Value::Number(number.clone())),
            _ => Err(ShapeError::WrongType {
                path,
                expected: "number",
            }),
        },
        PartKind::List => match value {
            Value::Array(items) => Ok(if items.is_empty() {
                Value::Null
            } else {
                Value::Array(items.clone())
            }),
            _ => Err(ShapeError::WrongType {
                path,
                expected: "array",
            }),
        },
        PartKind::Files => match value {
            Value::Array(items) => Ok(Value::Array(items.clone())),
            _ => Err(ShapeError::WrongType {
                path,
                expected: "array",
            }),
        },
        PartKind::Uuid => match value {
            Value::String(text) => match canonical_uuid(text) {
                Some(uuid) => Ok(Value::String(uuid)),
                None => Err(ShapeError::BadUuid { path }),
            },
            _ => Err(ShapeError::WrongType {
                path,
                expected: "string",
            }),
        },
        PartKind::Object => match value {
            Value::Object(map) => Ok(Value::Object(map.clone())),
            _ => Err(ShapeError::WrongType {
                path,
                expected: "object",
            }),
        },
    }
}

/// A canonical document -> the whole record as the API shows it.
pub fn present(object: &ObjectMetadata, stored: &Data) -> Data {
    let mut out = Data::new();
    for entry in key_entries(object) {
        let value = stored.get(&entry.key).cloned().unwrap_or(Value::Null);
        let shown = match entry.kind {
            KeyKind::Join => value,
            KeyKind::Scalar => present_scalar(&entry.field.field_type, &value),
            KeyKind::Composite => present_composite(entry.field, &value),
        };
        out.insert(entry.key, shown);
    }
    out
}

fn present_scalar(field_type: &FieldType, value: &Value) -> Value {
    match field_type {
        FieldType::Text => match value {
            Value::Null => Value::String(String::new()),
            other => other.clone(),
        },
        FieldType::Array | FieldType::MultiSelect => match value {
            Value::Null => Value::Array(Vec::new()),
            other => other.clone(),
        },
        FieldType::DateTime => match value {
            Value::String(text) => Value::String(datetime_to_shown(text)),
            other => other.clone(),
        },
        FieldType::RawJson => jsonb_key_order(value),
        _ => value.clone(),
    }
}

/// A JSON value with the keys of every object in the order Postgres'
/// `jsonb` keeps them: **shorter keys first, keys of one length bytewise**
/// (the reference answers a RAW_JSON column from `jsonb`; this store keeps
/// keys sorted bytewise, which differs as soon as keys differ in length:
/// `id, text, subject, receivedAt` in the reference, `id, receivedAt,
/// subject, text` here). Arrays keep their order.
fn jsonb_key_order(value: &Value) -> Value {
    match value {
        Value::Object(map) => {
            let mut entries: Vec<(&String, &Value)> = map.iter().collect();
            entries.sort_by(|(a, _), (b, _)| {
                a.len()
                    .cmp(&b.len())
                    .then_with(|| a.as_bytes().cmp(b.as_bytes()))
            });
            Value::Object(
                entries
                    .into_iter()
                    .map(|(key, inner)| (key.clone(), jsonb_key_order(inner)))
                    .collect(),
            )
        }
        Value::Array(items) => Value::Array(items.iter().map(jsonb_key_order).collect()),
        other => other.clone(),
    }
}

/// How `present` shows a composite part: decided from the field type and
/// the part's name, as data - `currencyCode` and the rich-text parts are
/// exactly what the part's column kind would get wrong.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Show {
    /// Shown unchanged; null stays null.
    Keep,
    /// Null becomes the empty string.
    EmptyString,
    /// Null becomes the empty array.
    EmptyArray,
    /// The keys of an object in the order of `jsonb`; null stays null.
    Json,
}

fn composite_part_show(field_type: &FieldType, part: &str) -> Show {
    match (field_type, part) {
        // An actor's `name` is shown like the other text parts; its other
        // parts are shown as stored.
        (FieldType::Actor, "name") => Show::EmptyString,
        (FieldType::Actor, _) => Show::Keep,
        (FieldType::Currency, "currencyCode") => Show::Keep,
        (FieldType::RichText, "blocknote")
        | (FieldType::RichText, "tiptap")
        | (FieldType::RichText, "files") => Show::Keep,
        (FieldType::Phones, "primaryPhoneCategory") => Show::Keep,
        (FieldType::Emails, "categories") => Show::Json,
        (FieldType::Address, "addressLat")
        | (FieldType::Address, "addressLng")
        | (FieldType::Currency, "amountMicros") => Show::Keep,
        (_, "additionalEmails") | (_, "additionalPhones") | (_, "secondaryLinks") => {
            Show::EmptyArray
        }
        _ => Show::EmptyString,
    }
}

fn present_composite(field: &FieldMetadata, value: &Value) -> Value {
    let parts = match value {
        Value::Object(parts) => Some(parts),
        _ => None,
    };
    let mut out = Data::new();
    for sub in composite_sub_fields(&field.field_type) {
        let value = parts
            .and_then(|parts| parts.get(sub.name))
            .cloned()
            .unwrap_or(Value::Null);
        let shown = match composite_part_show(&field.field_type, sub.name) {
            Show::Keep => value,
            Show::Json => jsonb_key_order(&value),
            Show::EmptyString => match value {
                Value::Null => Value::String(String::new()),
                other => other,
            },
            Show::EmptyArray => match value {
                Value::Null => Value::Array(Vec::new()),
                other => other,
            },
        };
        out.insert(sub.name.to_string(), shown);
    }
    Value::Object(out)
}

/// The 8-4-4-4-12 hex form, stored lower-case.
fn canonical_uuid(value: &str) -> Option<String> {
    let bytes = value.as_bytes();
    if bytes.len() != 36 {
        return None;
    }
    for (index, &byte) in bytes.iter().enumerate() {
        match index {
            8 | 13 | 18 | 23 => {
                if byte != b'-' {
                    return None;
                }
            }
            _ => {
                if !byte.is_ascii_hexdigit() {
                    return None;
                }
            }
        }
    }
    Some(value.to_ascii_lowercase())
}
