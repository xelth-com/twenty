//! Where a value sits in a record's `data`, and what kind of value it is -
//! the one place that decides which names may be written into a statement.
//!
//! A path is built only from keys of the object's stored layout
//! (`document::key_entries`) and the parts of a composite field
//! (`composite_sub_fields`), each of them also checked to be a plain
//! identifier. A name from a request that is not one of those never gets here.

use crate::document::{key_entries, KeyKind};
use crate::metadata::{composite_sub_fields, FieldType, ObjectMetadata};
use crate::Unsupported;

/// What a leaf holds, as far as filtering and ordering are concerned.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LeafKind {
    /// A UUID, stored as lower-case hyphenated text; Postgres orders it
    /// bytewise, which is the order of that text.
    Uuid,
    /// Text. Postgres compares it by collation, we by code point.
    Text,
    /// A number (a float, an integer, a decimal part held as a JSON number).
    Number,
    Boolean,
    /// A fixed-width UTC string with microseconds (ARCHITECTURE section 8).
    DateTime,
    /// A kind this version does not filter or order by; the name says why.
    Other(&'static str),
}

/// A value of a record, addressed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Leaf {
    /// The segments below `data`, for example `["name", "firstName"]`.
    pub path: Vec<String>,
    /// How the leaf is named in a message: `name.firstName`.
    pub display: String,
    pub kind: LeafKind,
    /// True for a text whose empty form is `''` in the reference, so that the
    /// reference widens some comparisons with `OR f IS NULL` or the other way
    /// round (eck/docs/upstream/02, "Null-equivalent rule").
    pub null_equivalent_text: bool,
}

impl Leaf {
    /// The expression that reads the leaf in a statement over a row:
    /// `data.name.firstName`. Every segment was checked when the leaf was made.
    pub fn expr(&self) -> String {
        format!("data.{}", self.path.join("."))
    }
}

/// A plain identifier: what a path segment must be to be written as text.
pub fn is_identifier(segment: &str) -> bool {
    let mut chars = segment.chars();
    matches!(chars.next(), Some(c) if c.is_ascii_alphabetic() || c == '_')
        && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
        && segment.len() <= 63
}

fn scalar_kind(field_type: &FieldType) -> (LeafKind, bool) {
    match field_type {
        FieldType::Uuid => (LeafKind::Uuid, false),
        FieldType::Text => (LeafKind::Text, true),
        FieldType::Number | FieldType::Position => (LeafKind::Number, false),
        FieldType::Boolean => (LeafKind::Boolean, false),
        FieldType::DateTime => (LeafKind::DateTime, false),
        FieldType::Date => (LeafKind::Other("a date"), false),
        FieldType::Select | FieldType::Rating => (LeafKind::Other("a select"), false),
        FieldType::MultiSelect => (LeafKind::Other("a multi-select"), false),
        FieldType::Array => (LeafKind::Other("a list of text"), false),
        FieldType::RawJson | FieldType::Files => (LeafKind::Other("a JSON value"), false),
        FieldType::Numeric => (LeafKind::Other("a decimal number held as text"), false),
        _ => (LeafKind::Other("a field of this type"), false),
    }
}

fn part_kind(field_type: &FieldType, part: &str) -> (LeafKind, bool) {
    match (field_type, part) {
        (FieldType::Currency, "amountMicros")
        | (FieldType::Address, "addressLat")
        | (FieldType::Address, "addressLng") => (LeafKind::Number, false),
        (FieldType::Currency, "currencyCode") => (LeafKind::Text, false),
        (FieldType::Actor, "source") => (LeafKind::Other("a select"), false),
        (FieldType::Actor, "workspaceMemberId") => (LeafKind::Uuid, false),
        (FieldType::Actor, "context") => (LeafKind::Other("a JSON value"), false),
        (_, "additionalEmails") | (_, "additionalPhones") | (_, "secondaryLinks") => {
            (LeafKind::Other("a list"), false)
        }
        (FieldType::RichText, _) => (LeafKind::Other("rich text"), false),
        _ => (LeafKind::Text, true),
    }
}

/// Resolves the name a request uses - a field's name, or a join column's name
/// such as `companyId` - and, for a composite field, the part, to a leaf.
pub fn resolve_leaf(
    object: &ObjectMetadata,
    key: &str,
    part: Option<&str>,
) -> Result<Leaf, Unsupported> {
    let entries = key_entries(object);
    let Some(entry) = entries.iter().find(|entry| entry.key == key) else {
        // A relation field is addressed by its join column, never by its name.
        if object
            .field_by_name(key)
            .is_some_and(|field| field.field_type.is_relation())
        {
            return Err(Unsupported::new(format!(
                "`{key}` of {}: a relation field (filter or order by its id column instead)",
                object.name_singular
            )));
        }
        return Err(Unsupported::new(format!(
            "`{key}` is not a field of {}",
            object.name_singular
        )));
    };
    if !is_identifier(&entry.key) {
        return Err(Unsupported::new(format!(
            "`{key}` of {}: the name is not a plain identifier",
            object.name_singular
        )));
    }
    match entry.kind {
        KeyKind::Join => {
            if let Some(part) = part {
                return Err(Unsupported::new(format!(
                    "`{key}.{part}`: `{key}` has no parts"
                )));
            }
            Ok(Leaf {
                path: vec![entry.key.clone()],
                display: entry.key.clone(),
                kind: LeafKind::Uuid,
                null_equivalent_text: false,
            })
        }
        KeyKind::Scalar => {
            if let Some(part) = part {
                return Err(Unsupported::new(format!(
                    "`{key}.{part}`: `{key}` has no parts"
                )));
            }
            let (kind, null_equivalent_text) = scalar_kind(&entry.field.field_type);
            Ok(Leaf {
                path: vec![entry.key.clone()],
                display: entry.key.clone(),
                kind,
                null_equivalent_text,
            })
        }
        KeyKind::Composite => {
            let Some(part) = part else {
                return Err(Unsupported::new(format!(
                    "`{key}` is a composite field: name one of its parts"
                )));
            };
            let sub = composite_sub_fields(&entry.field.field_type)
                .iter()
                .find(|sub| sub.name == part)
                .ok_or_else(|| Unsupported::new(format!("`{part}` is not a part of `{key}`")))?;
            if !is_identifier(sub.name) {
                return Err(Unsupported::new(format!(
                    "`{key}.{part}`: the name is not a plain identifier"
                )));
            }
            let (kind, null_equivalent_text) = part_kind(&entry.field.field_type, sub.name);
            Ok(Leaf {
                path: vec![entry.key.clone(), sub.name.to_string()],
                display: format!("{key}.{part}"),
                kind,
                null_equivalent_text,
            })
        }
    }
}

/// True when the field of this name is composite (a filter or an order on it
/// names a part next).
pub fn is_composite_key(object: &ObjectMetadata, key: &str) -> bool {
    key_entries(object)
        .iter()
        .any(|entry| entry.key == key && entry.kind == KeyKind::Composite)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::person;

    #[test]
    fn scalars_composite_parts_and_join_columns_resolve() {
        let object = person();
        let leaf = resolve_leaf(&object, "jobTitle", None).unwrap();
        assert_eq!(leaf.path, ["jobTitle"]);
        assert_eq!(leaf.kind, LeafKind::Text);
        assert!(leaf.null_equivalent_text);
        assert_eq!(leaf.expr(), "data.jobTitle");

        let leaf = resolve_leaf(&object, "name", Some("firstName")).unwrap();
        assert_eq!(leaf.path, ["name", "firstName"]);
        assert_eq!(leaf.display, "name.firstName");
        assert_eq!(leaf.expr(), "data.name.firstName");

        let leaf = resolve_leaf(&object, "companyId", None).unwrap();
        assert_eq!(leaf.kind, LeafKind::Uuid);
        assert_eq!(
            resolve_leaf(&object, "position", None).unwrap().kind,
            LeafKind::Number
        );
        assert_eq!(
            resolve_leaf(&object, "createdAt", None).unwrap().kind,
            LeafKind::DateTime
        );
        assert_eq!(
            resolve_leaf(&object, "id", None).unwrap().kind,
            LeafKind::Uuid
        );
    }

    #[test]
    fn a_name_that_is_not_in_the_stored_layout_never_becomes_a_path() {
        let object = person();
        for key in [
            "nope",
            "data",
            "name; DROP",
            "company",
            "name.firstName",
            "",
        ] {
            assert!(
                resolve_leaf(&object, key, None).is_err(),
                "{key:?} must not resolve"
            );
        }
        // A composite needs a part, and only a real one.
        assert!(resolve_leaf(&object, "name", None).is_err());
        assert!(resolve_leaf(&object, "name", Some("middleName")).is_err());
        assert!(resolve_leaf(&object, "name", Some("firstName`)")).is_err());
        // A scalar has no parts.
        assert!(resolve_leaf(&object, "jobTitle", Some("x")).is_err());
        // The relation field is named in the refusal.
        let err = resolve_leaf(&object, "company", None).unwrap_err();
        assert!(err.0.contains("company"), "{err}");
    }

    #[test]
    fn identifiers() {
        assert!(is_identifier("firstName"));
        assert!(is_identifier("_x1"));
        assert!(!is_identifier("1x"));
        assert!(!is_identifier("a-b"));
        assert!(!is_identifier("a b"));
        assert!(!is_identifier(""));
        assert!(!is_identifier(&"a".repeat(64)));
    }
}
