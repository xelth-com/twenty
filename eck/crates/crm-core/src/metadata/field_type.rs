//! Field types, composite definitions and column kinds (WP-010 section 1).

/// One variant per upstream field-metadata type, plus `Unknown` so that a
/// type added by a future upstream release never stops metadata loading.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum FieldType {
    Actor,
    Address,
    Array,
    Boolean,
    Currency,
    Date,
    DateTime,
    Emails,
    Files,
    FullName,
    Links,
    MorphRelation,
    MultiSelect,
    Number,
    Numeric,
    Phones,
    Position,
    Rating,
    RawJson,
    Relation,
    RichText,
    Select,
    Text,
    TsVector,
    Uuid,
    Unknown(String),
}

impl FieldType {
    /// Maps the upstream spelling (as stored in `core."fieldMetadata".type`)
    /// to a variant; any other string becomes `Unknown(that string)`.
    pub fn from_upstream(s: &str) -> FieldType {
        match s {
            "ACTOR" => FieldType::Actor,
            "ADDRESS" => FieldType::Address,
            "ARRAY" => FieldType::Array,
            "BOOLEAN" => FieldType::Boolean,
            "CURRENCY" => FieldType::Currency,
            "DATE" => FieldType::Date,
            "DATE_TIME" => FieldType::DateTime,
            "EMAILS" => FieldType::Emails,
            "FILES" => FieldType::Files,
            "FULL_NAME" => FieldType::FullName,
            "LINKS" => FieldType::Links,
            "MORPH_RELATION" => FieldType::MorphRelation,
            "MULTI_SELECT" => FieldType::MultiSelect,
            "NUMBER" => FieldType::Number,
            "NUMERIC" => FieldType::Numeric,
            "PHONES" => FieldType::Phones,
            "POSITION" => FieldType::Position,
            "RATING" => FieldType::Rating,
            "RAW_JSON" => FieldType::RawJson,
            "RELATION" => FieldType::Relation,
            "RICH_TEXT" => FieldType::RichText,
            "SELECT" => FieldType::Select,
            "TEXT" => FieldType::Text,
            "TS_VECTOR" => FieldType::TsVector,
            "UUID" => FieldType::Uuid,
            other => FieldType::Unknown(other.to_string()),
        }
    }

    /// The inverse of `from_upstream`.
    pub fn as_upstream(&self) -> &str {
        match self {
            FieldType::Actor => "ACTOR",
            FieldType::Address => "ADDRESS",
            FieldType::Array => "ARRAY",
            FieldType::Boolean => "BOOLEAN",
            FieldType::Currency => "CURRENCY",
            FieldType::Date => "DATE",
            FieldType::DateTime => "DATE_TIME",
            FieldType::Emails => "EMAILS",
            FieldType::Files => "FILES",
            FieldType::FullName => "FULL_NAME",
            FieldType::Links => "LINKS",
            FieldType::MorphRelation => "MORPH_RELATION",
            FieldType::MultiSelect => "MULTI_SELECT",
            FieldType::Number => "NUMBER",
            FieldType::Numeric => "NUMERIC",
            FieldType::Phones => "PHONES",
            FieldType::Position => "POSITION",
            FieldType::Rating => "RATING",
            FieldType::RawJson => "RAW_JSON",
            FieldType::Relation => "RELATION",
            FieldType::RichText => "RICH_TEXT",
            FieldType::Select => "SELECT",
            FieldType::Text => "TEXT",
            FieldType::TsVector => "TS_VECTOR",
            FieldType::Uuid => "UUID",
            FieldType::Unknown(s) => s,
        }
    }

    pub fn is_composite(&self) -> bool {
        matches!(
            self,
            FieldType::Actor
                | FieldType::Address
                | FieldType::Currency
                | FieldType::Emails
                | FieldType::FullName
                | FieldType::Links
                | FieldType::Phones
                | FieldType::RichText
        )
    }

    pub fn is_relation(&self) -> bool {
        matches!(self, FieldType::Relation | FieldType::MorphRelation)
    }
}

/// One sub-field of a composite field.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubField {
    pub name: &'static str,
    pub kind: FieldType,
    pub required: bool,
}

const ACTOR_SUB_FIELDS: &[SubField] = &[
    SubField {
        name: "source",
        kind: FieldType::Select,
        required: false,
    },
    SubField {
        name: "workspaceMemberId",
        kind: FieldType::Uuid,
        required: false,
    },
    SubField {
        name: "name",
        kind: FieldType::Text,
        required: true,
    },
    SubField {
        name: "context",
        kind: FieldType::RawJson,
        required: false,
    },
];

const ADDRESS_SUB_FIELDS: &[SubField] = &[
    SubField {
        name: "addressStreet1",
        kind: FieldType::Text,
        required: false,
    },
    SubField {
        name: "addressStreet2",
        kind: FieldType::Text,
        required: false,
    },
    SubField {
        name: "addressCity",
        kind: FieldType::Text,
        required: false,
    },
    SubField {
        name: "addressPostcode",
        kind: FieldType::Text,
        required: false,
    },
    SubField {
        name: "addressState",
        kind: FieldType::Text,
        required: false,
    },
    SubField {
        name: "addressCountry",
        kind: FieldType::Text,
        required: false,
    },
    SubField {
        name: "addressLat",
        kind: FieldType::Numeric,
        required: false,
    },
    SubField {
        name: "addressLng",
        kind: FieldType::Numeric,
        required: false,
    },
];

const CURRENCY_SUB_FIELDS: &[SubField] = &[
    SubField {
        name: "amountMicros",
        kind: FieldType::Numeric,
        required: false,
    },
    SubField {
        name: "currencyCode",
        kind: FieldType::Text,
        required: false,
    },
];

const EMAILS_SUB_FIELDS: &[SubField] = &[
    SubField {
        name: "primaryEmail",
        kind: FieldType::Text,
        required: false,
    },
    SubField {
        name: "additionalEmails",
        kind: FieldType::RawJson,
        required: false,
    },
    SubField {
        name: "categories",
        kind: FieldType::RawJson,
        required: false,
    },
];

const FULL_NAME_SUB_FIELDS: &[SubField] = &[
    SubField {
        name: "firstName",
        kind: FieldType::Text,
        required: false,
    },
    SubField {
        name: "lastName",
        kind: FieldType::Text,
        required: false,
    },
];

const LINKS_SUB_FIELDS: &[SubField] = &[
    SubField {
        name: "primaryLinkLabel",
        kind: FieldType::Text,
        required: false,
    },
    SubField {
        name: "primaryLinkUrl",
        kind: FieldType::Text,
        required: false,
    },
    SubField {
        name: "secondaryLinks",
        kind: FieldType::RawJson,
        required: false,
    },
];

const PHONES_SUB_FIELDS: &[SubField] = &[
    SubField {
        name: "primaryPhoneNumber",
        kind: FieldType::Text,
        required: false,
    },
    SubField {
        name: "primaryPhoneCountryCode",
        kind: FieldType::Text,
        required: false,
    },
    SubField {
        name: "primaryPhoneCallingCode",
        kind: FieldType::Text,
        required: false,
    },
    SubField {
        name: "primaryPhoneCategory",
        kind: FieldType::Text,
        required: false,
    },
    SubField {
        name: "additionalPhones",
        kind: FieldType::RawJson,
        required: false,
    },
];

const RICH_TEXT_SUB_FIELDS: &[SubField] = &[
    SubField {
        name: "blocknote",
        kind: FieldType::Text,
        required: false,
    },
    SubField {
        name: "markdown",
        kind: FieldType::Text,
        required: false,
    },
    SubField {
        name: "tiptap",
        kind: FieldType::Text,
        required: false,
    },
    SubField {
        name: "files",
        kind: FieldType::Files,
        required: false,
    },
];

/// The sub-fields of a composite field, in upstream order; empty for a
/// non-composite type.
pub fn composite_sub_fields(field_type: &FieldType) -> &'static [SubField] {
    match field_type {
        FieldType::Actor => ACTOR_SUB_FIELDS,
        FieldType::Address => ADDRESS_SUB_FIELDS,
        FieldType::Currency => CURRENCY_SUB_FIELDS,
        FieldType::Emails => EMAILS_SUB_FIELDS,
        FieldType::FullName => FULL_NAME_SUB_FIELDS,
        FieldType::Links => LINKS_SUB_FIELDS,
        FieldType::Phones => PHONES_SUB_FIELDS,
        FieldType::RichText => RICH_TEXT_SUB_FIELDS,
        _ => &[],
    }
}

/// The Postgres column kind a field maps to; `None` for composite types,
/// relation types and `Unknown`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ColumnKind {
    Text,
    TextArray,
    Uuid,
    Numeric,
    Float,
    Boolean,
    TimestampTz,
    Date,
    Enum,
    EnumArray,
    Jsonb,
    TsVector,
}

pub fn column_kind(field_type: &FieldType) -> Option<ColumnKind> {
    match field_type {
        FieldType::Text => Some(ColumnKind::Text),
        FieldType::Array => Some(ColumnKind::TextArray),
        FieldType::Uuid => Some(ColumnKind::Uuid),
        FieldType::Numeric => Some(ColumnKind::Numeric),
        FieldType::Number | FieldType::Position => Some(ColumnKind::Float),
        FieldType::Boolean => Some(ColumnKind::Boolean),
        FieldType::DateTime => Some(ColumnKind::TimestampTz),
        FieldType::Date => Some(ColumnKind::Date),
        FieldType::Select | FieldType::Rating => Some(ColumnKind::Enum),
        FieldType::MultiSelect => Some(ColumnKind::EnumArray),
        FieldType::RawJson | FieldType::Files => Some(ColumnKind::Jsonb),
        FieldType::TsVector => Some(ColumnKind::TsVector),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL_UPSTREAM: &[&str] = &[
        "ACTOR",
        "ADDRESS",
        "ARRAY",
        "BOOLEAN",
        "CURRENCY",
        "DATE",
        "DATE_TIME",
        "EMAILS",
        "FILES",
        "FULL_NAME",
        "LINKS",
        "MORPH_RELATION",
        "MULTI_SELECT",
        "NUMBER",
        "NUMERIC",
        "PHONES",
        "POSITION",
        "RATING",
        "RAW_JSON",
        "RELATION",
        "RICH_TEXT",
        "SELECT",
        "TEXT",
        "TS_VECTOR",
        "UUID",
    ];

    #[test]
    fn every_upstream_type_round_trips() {
        for s in ALL_UPSTREAM {
            let ft = FieldType::from_upstream(s);
            assert_eq!(ft.as_upstream(), *s);
            assert!(!matches!(ft, FieldType::Unknown(_)), "{}", s);
        }
    }

    #[test]
    fn unknown_type_round_trips() {
        let ft = FieldType::from_upstream("HOLOGRAM");
        assert_eq!(ft, FieldType::Unknown("HOLOGRAM".to_string()));
        assert_eq!(ft.as_upstream(), "HOLOGRAM");
    }

    #[test]
    fn composite_and_relation_predicates() {
        for s in [
            "ACTOR",
            "ADDRESS",
            "CURRENCY",
            "EMAILS",
            "FULL_NAME",
            "LINKS",
            "PHONES",
            "RICH_TEXT",
        ] {
            assert!(FieldType::from_upstream(s).is_composite(), "{}", s);
        }
        for s in ["TEXT", "UUID", "RELATION", "MORPH_RELATION"] {
            assert!(!FieldType::from_upstream(s).is_composite(), "{}", s);
        }
        assert!(FieldType::from_upstream("RELATION").is_relation());
        assert!(FieldType::from_upstream("MORPH_RELATION").is_relation());
        assert!(!FieldType::from_upstream("TEXT").is_relation());
        assert!(!FieldType::Unknown("X".into()).is_composite());
        assert!(!FieldType::Unknown("X".into()).is_relation());
    }

    #[test]
    fn composite_sub_fields_order() {
        let names = |ft: FieldType| -> Vec<&'static str> {
            composite_sub_fields(&ft).iter().map(|s| s.name).collect()
        };
        assert_eq!(
            names(FieldType::Actor),
            vec!["source", "workspaceMemberId", "name", "context"]
        );
        assert_eq!(names(FieldType::FullName), vec!["firstName", "lastName"]);
        assert_eq!(
            names(FieldType::RichText),
            vec!["blocknote", "markdown", "tiptap", "files"]
        );
        assert_eq!(
            names(FieldType::Address),
            vec![
                "addressStreet1",
                "addressStreet2",
                "addressCity",
                "addressPostcode",
                "addressState",
                "addressCountry",
                "addressLat",
                "addressLng"
            ]
        );
        assert!(composite_sub_fields(&FieldType::Text).is_empty());
        assert!(composite_sub_fields(&FieldType::Unknown("X".into()).clone()).is_empty());
    }

    #[test]
    fn column_kinds() {
        let kind = |s: &str| column_kind(&FieldType::from_upstream(s));
        assert_eq!(kind("TEXT"), Some(ColumnKind::Text));
        assert_eq!(kind("ARRAY"), Some(ColumnKind::TextArray));
        assert_eq!(kind("UUID"), Some(ColumnKind::Uuid));
        assert_eq!(kind("NUMERIC"), Some(ColumnKind::Numeric));
        assert_eq!(kind("NUMBER"), Some(ColumnKind::Float));
        assert_eq!(kind("POSITION"), Some(ColumnKind::Float));
        assert_eq!(kind("BOOLEAN"), Some(ColumnKind::Boolean));
        assert_eq!(kind("DATE_TIME"), Some(ColumnKind::TimestampTz));
        assert_eq!(kind("DATE"), Some(ColumnKind::Date));
        assert_eq!(kind("SELECT"), Some(ColumnKind::Enum));
        assert_eq!(kind("RATING"), Some(ColumnKind::Enum));
        assert_eq!(kind("MULTI_SELECT"), Some(ColumnKind::EnumArray));
        assert_eq!(kind("RAW_JSON"), Some(ColumnKind::Jsonb));
        assert_eq!(kind("FILES"), Some(ColumnKind::Jsonb));
        assert_eq!(kind("TS_VECTOR"), Some(ColumnKind::TsVector));
        for s in [
            "ACTOR",
            "ADDRESS",
            "CURRENCY",
            "EMAILS",
            "FULL_NAME",
            "LINKS",
            "PHONES",
            "RICH_TEXT",
            "RELATION",
            "MORPH_RELATION",
        ] {
            assert_eq!(kind(s), None, "{}", s);
        }
        assert_eq!(column_kind(&FieldType::Unknown("HOLOGRAM".into())), None);
    }
}
