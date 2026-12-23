//! Q-004 `composite_type_definitions`: the table of composite field types
//! with every flag the ported functions read.
//!
//! Ports, file by file (all under `packages/twenty-shared/src/`):
//!
//! - `types/composite-types/composite-type.interface.ts` (the
//!   `CompositeProperty` shape) -> [`CompositeProperty`]
//! - `types/composite-types/composite-type-definitions.ts` ->
//!   [`composite_type_definition`] / [`composite_type_definitions`]
//! - `types/composite-types/{actor,address,currency,emails,full-name,links,phones,rich-text}.composite-type.ts`
//!   -> the eight `*_COMPOSITE_TYPE` tables below, flags copied one by one
//! - `types/composite-types/actor.composite-type.ts` also declares
//!   `FieldActorSource` -> [`FieldActorSource`] and the `source` options
//! - `constants/CurrencyCode.ts` -> [`CURRENCY_CODES`] /
//!   [`is_currency_code`]
//! - `constants/RichTextBlocknoteDeprecationReason.ts` ->
//!   [`RICH_TEXT_BLOCKNOTE_DEPRECATION_REASON`]
//!
//! `crm-core`'s `composite_sub_fields` carries only name/kind/required; the
//! drift test at the bottom pins this table's names and kinds to it (and
//! documents the one deliberate `required` divergence: upstream's ACTOR
//! `source` has `isRequired: true` on write input, crm-core's stored-document
//! `required` is `false`).

use crm_core::metadata::FieldType;

/// `RICH_TEXT_BLOCKNOTE_DEPRECATION_REASON`.
pub const RICH_TEXT_BLOCKNOTE_DEPRECATION_REASON: &str =
    "Use markdown or tiptap instead. This value is cleared whenever the field is written in another format.";

/// `FieldActorSource` (`actor.composite-type.ts`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FieldActorSource {
    Email,
    Calendar,
    Workflow,
    Agent,
    Api,
    Import,
    Manual,
    System,
    Webhook,
    Application,
}

impl FieldActorSource {
    /// Every source of the upstream enum, in upstream declaration order.
    pub const ALL: &'static [Self] = &[
        Self::Email,
        Self::Calendar,
        Self::Workflow,
        Self::Agent,
        Self::Api,
        Self::Import,
        Self::Manual,
        Self::System,
        Self::Webhook,
        Self::Application,
    ];

    /// The exact upstream string of this source.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Email => "EMAIL",
            Self::Calendar => "CALENDAR",
            Self::Workflow => "WORKFLOW",
            Self::Agent => "AGENT",
            Self::Api => "API",
            Self::Import => "IMPORT",
            Self::Manual => "MANUAL",
            Self::System => "SYSTEM",
            Self::Webhook => "WEBHOOK",
            Self::Application => "APPLICATION",
        }
    }

    /// Parses an upstream source string; `None` when unknown.
    pub fn from_code(code: &str) -> Option<Self> {
        match code {
            "EMAIL" => Some(Self::Email),
            "CALENDAR" => Some(Self::Calendar),
            "WORKFLOW" => Some(Self::Workflow),
            "AGENT" => Some(Self::Agent),
            "API" => Some(Self::Api),
            "IMPORT" => Some(Self::Import),
            "MANUAL" => Some(Self::Manual),
            "SYSTEM" => Some(Self::System),
            "WEBHOOK" => Some(Self::Webhook),
            "APPLICATION" => Some(Self::Application),
            _ => None,
        }
    }
}

/// The `options` entries of the ACTOR `source` sub-field: label is the
/// lowercased enum key, value the key, position the declaration index.
/// Upstream mints a random `uuid v4` id per boot for each option, which is
/// not modelled here.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CompositeSelectOption {
    pub label: &'static str,
    pub value: &'static str,
    pub position: u32,
}

const FIELD_ACTOR_SOURCE_OPTIONS: &[CompositeSelectOption] = &[
    CompositeSelectOption {
        label: "email",
        value: "EMAIL",
        position: 0,
    },
    CompositeSelectOption {
        label: "calendar",
        value: "CALENDAR",
        position: 1,
    },
    CompositeSelectOption {
        label: "workflow",
        value: "WORKFLOW",
        position: 2,
    },
    CompositeSelectOption {
        label: "agent",
        value: "AGENT",
        position: 3,
    },
    CompositeSelectOption {
        label: "api",
        value: "API",
        position: 4,
    },
    CompositeSelectOption {
        label: "import",
        value: "IMPORT",
        position: 5,
    },
    CompositeSelectOption {
        label: "manual",
        value: "MANUAL",
        position: 6,
    },
    CompositeSelectOption {
        label: "system",
        value: "SYSTEM",
        position: 7,
    },
    CompositeSelectOption {
        label: "webhook",
        value: "WEBHOOK",
        position: 8,
    },
    CompositeSelectOption {
        label: "application",
        value: "APPLICATION",
        position: 9,
    },
];

/// `hidden`: `false`, `'input'` (hidden from write input), `'output'`
/// (hidden from reads) or `true` (hidden from both).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CompositeHidden {
    NotHidden,
    Input,
    Output,
    Fully,
}

impl CompositeHidden {
    /// The exact upstream value: `false`, `'input'`, `'output'` or `true`.
    pub const fn as_value(self) -> &'static str {
        match self {
            Self::NotHidden => "false",
            Self::Input => "input",
            Self::Output => "output",
            Self::Fully => "true",
        }
    }

    pub const fn is_hidden_from_input(self) -> bool {
        matches!(self, Self::Input | Self::Fully)
    }

    pub const fn is_hidden_from_output(self) -> bool {
        matches!(self, Self::Output | Self::Fully)
    }
}

/// `CompositeProperty`: one sub-field of a composite type.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompositeProperty {
    pub name: &'static str,
    /// The sub-field's own type (`type` upstream).
    pub field_type: FieldType,
    pub hidden: CompositeHidden,
    pub is_required: bool,
    /// Defaults to `false` upstream when absent.
    pub is_included_in_unique_constraint: bool,
    /// Defaults to `false` upstream when absent; no sub-field in these
    /// tables sets it.
    pub is_array: bool,
    pub deprecation_reason: Option<&'static str>,
    /// Only the ACTOR `source` sub-field carries options.
    pub options: &'static [CompositeSelectOption],
}

/// `CompositeType`: a composite type and its ordered sub-fields.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompositeTypeDefinition {
    /// The composite type itself.
    pub field_type: FieldType,
    pub properties: &'static [CompositeProperty],
}

macro_rules! property {
    ($name:literal, $kind:ident, hidden $hidden:expr, required $required:expr) => {
        CompositeProperty {
            name: $name,
            field_type: FieldType::$kind,
            hidden: $hidden,
            is_required: $required,
            is_included_in_unique_constraint: false,
            is_array: false,
            deprecation_reason: None,
            options: &[],
        }
    };
}

/// `linksCompositeType`.
pub const LINKS_COMPOSITE_TYPE: CompositeTypeDefinition = CompositeTypeDefinition {
    field_type: FieldType::Links,
    properties: &[
        property!("primaryLinkLabel", Text, hidden CompositeHidden::NotHidden, required false),
        CompositeProperty {
            is_included_in_unique_constraint: true,
            ..property!("primaryLinkUrl", Text, hidden CompositeHidden::NotHidden, required false)
        },
        property!("secondaryLinks", RawJson, hidden CompositeHidden::NotHidden, required false),
    ],
};

/// `currencyCompositeType`.
pub const CURRENCY_COMPOSITE_TYPE: CompositeTypeDefinition = CompositeTypeDefinition {
    field_type: FieldType::Currency,
    properties: &[
        property!("amountMicros", Numeric, hidden CompositeHidden::NotHidden, required false),
        property!("currencyCode", Text, hidden CompositeHidden::NotHidden, required false),
    ],
};

/// `fullNameCompositeType`.
pub const FULL_NAME_COMPOSITE_TYPE: CompositeTypeDefinition = CompositeTypeDefinition {
    field_type: FieldType::FullName,
    properties: &[
        property!("firstName", Text, hidden CompositeHidden::NotHidden, required false),
        property!("lastName", Text, hidden CompositeHidden::NotHidden, required false),
    ],
};

/// `addressCompositeType`.
pub const ADDRESS_COMPOSITE_TYPE: CompositeTypeDefinition = CompositeTypeDefinition {
    field_type: FieldType::Address,
    properties: &[
        property!("addressStreet1", Text, hidden CompositeHidden::NotHidden, required false),
        property!("addressStreet2", Text, hidden CompositeHidden::NotHidden, required false),
        property!("addressCity", Text, hidden CompositeHidden::NotHidden, required false),
        property!("addressPostcode", Text, hidden CompositeHidden::NotHidden, required false),
        property!("addressState", Text, hidden CompositeHidden::NotHidden, required false),
        property!("addressCountry", Text, hidden CompositeHidden::NotHidden, required false),
        property!("addressLat", Numeric, hidden CompositeHidden::NotHidden, required false),
        property!("addressLng", Numeric, hidden CompositeHidden::NotHidden, required false),
    ],
};

/// `actorCompositeType`.
pub const ACTOR_COMPOSITE_TYPE: CompositeTypeDefinition = CompositeTypeDefinition {
    field_type: FieldType::Actor,
    properties: &[
        CompositeProperty {
            options: FIELD_ACTOR_SOURCE_OPTIONS,
            ..property!("source", Select, hidden CompositeHidden::NotHidden, required true)
        },
        property!("workspaceMemberId", Uuid, hidden CompositeHidden::Input, required false),
        property!("name", Text, hidden CompositeHidden::Input, required true),
        property!("context", RawJson, hidden CompositeHidden::NotHidden, required false),
    ],
};

/// `emailsCompositeType`.
pub const EMAILS_COMPOSITE_TYPE: CompositeTypeDefinition = CompositeTypeDefinition {
    field_type: FieldType::Emails,
    properties: &[
        CompositeProperty {
            is_included_in_unique_constraint: true,
            ..property!("primaryEmail", Text, hidden CompositeHidden::NotHidden, required false)
        },
        property!("additionalEmails", RawJson, hidden CompositeHidden::NotHidden, required false),
        property!("categories", RawJson, hidden CompositeHidden::NotHidden, required false),
    ],
};

/// `phonesCompositeType`.
pub const PHONES_COMPOSITE_TYPE: CompositeTypeDefinition = CompositeTypeDefinition {
    field_type: FieldType::Phones,
    properties: &[
        CompositeProperty {
            is_included_in_unique_constraint: true,
            ..property!("primaryPhoneNumber", Text, hidden CompositeHidden::NotHidden, required false)
        },
        CompositeProperty {
            is_included_in_unique_constraint: true,
            ..property!("primaryPhoneCountryCode", Text, hidden CompositeHidden::NotHidden, required false)
        },
        CompositeProperty {
            is_included_in_unique_constraint: true,
            ..property!("primaryPhoneCallingCode", Text, hidden CompositeHidden::NotHidden, required false)
        },
        property!("primaryPhoneCategory", Text, hidden CompositeHidden::NotHidden, required false),
        property!("additionalPhones", RawJson, hidden CompositeHidden::NotHidden, required false),
    ],
};

/// `richTextCompositeType`.
pub const RICH_TEXT_COMPOSITE_TYPE: CompositeTypeDefinition = CompositeTypeDefinition {
    field_type: FieldType::RichText,
    properties: &[
        CompositeProperty {
            deprecation_reason: Some(RICH_TEXT_BLOCKNOTE_DEPRECATION_REASON),
            ..property!("blocknote", Text, hidden CompositeHidden::NotHidden, required false)
        },
        property!("markdown", Text, hidden CompositeHidden::NotHidden, required false),
        property!("tiptap", Text, hidden CompositeHidden::NotHidden, required false),
        property!("files", Files, hidden CompositeHidden::NotHidden, required false),
    ],
};

/// Every composite type, in the order of `composite-type-definitions.ts`.
pub const COMPOSITE_TYPE_DEFINITIONS: &[CompositeTypeDefinition] = &[
    LINKS_COMPOSITE_TYPE,
    CURRENCY_COMPOSITE_TYPE,
    FULL_NAME_COMPOSITE_TYPE,
    ADDRESS_COMPOSITE_TYPE,
    ACTOR_COMPOSITE_TYPE,
    EMAILS_COMPOSITE_TYPE,
    PHONES_COMPOSITE_TYPE,
    RICH_TEXT_COMPOSITE_TYPE,
];

/// Looks a composite type up in [`COMPOSITE_TYPE_DEFINITIONS`]; `None` for
/// non-composite (and unknown) types.
pub fn composite_type_definition(
    field_type: &FieldType,
) -> Option<&'static CompositeTypeDefinition> {
    COMPOSITE_TYPE_DEFINITIONS
        .iter()
        .find(|definition| &definition.field_type == field_type)
}

/// All composite type definitions, in map order.
pub fn composite_type_definitions() -> &'static [CompositeTypeDefinition] {
    COMPOSITE_TYPE_DEFINITIONS
}

/// `CurrencyCode` (constants/CurrencyCode.ts), every member in upstream
/// order. Generated from the TS enum, so the strings are exact.
pub const CURRENCY_CODES: &[&str] = &[
    "AED", "AFN", "ALL", "AMD", "AOA", "ARS", "AUD", "AWG", "AZN", "BAM", "BBD", "BDT", "BGN",
    "BHD", "BIF", "BMD", "BND", "BOB", "BRL", "BSD", "BTN", "BWP", "BYN", "BZD", "CAD", "CDF",
    "CHF", "CLP", "CLF", "CNY", "COP", "CRC", "CUP", "CVE", "CZK", "DJF", "DKK", "DOP", "DZD",
    "EGP", "ERN", "ETB", "EUR", "FJD", "FKP", "GBP", "GEL", "GHS", "GIP", "GMD", "GNF", "GTQ",
    "GYD", "HKD", "HNL", "HTG", "HUF", "IDR", "ILS", "INR", "IQD", "IRR", "ISK", "JMD", "JOD",
    "JPY", "KES", "KGS", "KHR", "KMF", "KPW", "KRW", "KWD", "KYD", "KZT", "LAK", "LBP", "LKR",
    "LRD", "LSL", "LYD", "MAD", "MDL", "MGA", "MKD", "MMK", "MNT", "MOP", "MRU", "MUR", "MVR",
    "MWK", "MXN", "MYR", "MZN", "NAD", "NGN", "NIO", "NOK", "NPR", "NZD", "OMR", "PAB", "PEN",
    "PGK", "PHP", "PKR", "PLN", "PYG", "QAR", "RON", "RSD", "RUB", "RWF", "SAR", "SBD", "SCR",
    "SDG", "SEK", "SGD", "SHP", "SLE", "SOS", "SRD", "SSP", "STN", "SVC", "SYP", "SZL", "THB",
    "TJS", "TMT", "TND", "TOP", "TRY", "TTD", "TWD", "TZS", "UAH", "UGX", "USD", "UYU", "UZS",
    "VES", "VND", "VUV", "WST", "XCD", "XCG", "XOF", "YER", "ZAR", "ZMW", "ZWG",
];
pub fn is_currency_code(value: &str) -> bool {
    CURRENCY_CODES.contains(&value)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crm_core::metadata::composite_sub_fields;

    #[test]
    fn names_and_kinds_equal_crm_core_for_every_composite_type() {
        for definition in COMPOSITE_TYPE_DEFINITIONS {
            let core = composite_sub_fields(&definition.field_type);
            let ours: Vec<&str> = definition
                .properties
                .iter()
                .map(|property| property.name)
                .collect();
            let theirs: Vec<&str> = core.iter().map(|sub| sub.name).collect();
            assert_eq!(ours, theirs, "{:?}", definition.field_type);
            for (property, sub) in definition.properties.iter().zip(core) {
                assert_eq!(
                    property.field_type,
                    sub.kind,
                    "{}.{}",
                    definition.field_type.as_upstream(),
                    property.name
                );
            }
        }
    }

    #[test]
    fn required_equals_crm_core_except_the_documented_actor_source_divergence() {
        for definition in COMPOSITE_TYPE_DEFINITIONS {
            for (property, sub) in definition
                .properties
                .iter()
                .zip(composite_sub_fields(&definition.field_type))
            {
                if definition.field_type == FieldType::Actor && property.name == "source" {
                    // Upstream's write-input `isRequired` is true;
                    // crm-core's stored-document `required` is false.
                    assert!(property.is_required);
                    assert!(!sub.required);
                    continue;
                }
                assert_eq!(
                    property.is_required,
                    sub.required,
                    "{}.{}",
                    definition.field_type.as_upstream(),
                    property.name
                );
            }
        }
    }

    #[test]
    fn composite_type_definition_looks_up_and_rejects() {
        assert_eq!(
            composite_type_definition(&FieldType::Links),
            Some(&LINKS_COMPOSITE_TYPE)
        );
        assert!(composite_type_definition(&FieldType::Text).is_none());
        assert!(composite_type_definition(&FieldType::Unknown("X".into())).is_none());
    }

    #[test]
    fn definitions_are_in_upstream_map_order() {
        let types: Vec<&str> = COMPOSITE_TYPE_DEFINITIONS
            .iter()
            .map(|definition| definition.field_type.as_upstream())
            .collect();
        assert_eq!(
            types,
            vec![
                "LINKS",
                "CURRENCY",
                "FULL_NAME",
                "ADDRESS",
                "ACTOR",
                "EMAILS",
                "PHONES",
                "RICH_TEXT"
            ]
        );
    }

    #[test]
    fn unique_constraint_flags_match_the_ts_files() {
        let unique = |definition: &CompositeTypeDefinition| -> Vec<&str> {
            definition
                .properties
                .iter()
                .filter(|property| property.is_included_in_unique_constraint)
                .map(|property| property.name)
                .collect()
        };
        assert_eq!(unique(&LINKS_COMPOSITE_TYPE), vec!["primaryLinkUrl"]);
        assert!(unique(&CURRENCY_COMPOSITE_TYPE).is_empty());
        // firstName/lastName carry an explicit `false`.
        assert!(unique(&FULL_NAME_COMPOSITE_TYPE).is_empty());
        assert!(unique(&ADDRESS_COMPOSITE_TYPE).is_empty());
        assert!(unique(&ACTOR_COMPOSITE_TYPE).is_empty());
        assert_eq!(unique(&EMAILS_COMPOSITE_TYPE), vec!["primaryEmail"]);
        assert_eq!(
            unique(&PHONES_COMPOSITE_TYPE),
            vec![
                "primaryPhoneNumber",
                "primaryPhoneCountryCode",
                "primaryPhoneCallingCode"
            ]
        );
        assert!(unique(&RICH_TEXT_COMPOSITE_TYPE).is_empty());
    }

    #[test]
    fn hidden_flags_match_the_ts_files() {
        let hidden = |definition: &CompositeTypeDefinition| -> Vec<(&str, CompositeHidden)> {
            definition
                .properties
                .iter()
                .filter(|property| property.hidden != CompositeHidden::NotHidden)
                .map(|property| (property.name, property.hidden))
                .collect()
        };
        // Only the ACTOR type hides sub-fields, both from input.
        assert_eq!(
            hidden(&ACTOR_COMPOSITE_TYPE),
            vec![
                ("workspaceMemberId", CompositeHidden::Input),
                ("name", CompositeHidden::Input),
            ]
        );
        assert!(hidden(&LINKS_COMPOSITE_TYPE).is_empty());
        assert!(hidden(&CURRENCY_COMPOSITE_TYPE).is_empty());
        assert!(hidden(&FULL_NAME_COMPOSITE_TYPE).is_empty());
        assert!(hidden(&ADDRESS_COMPOSITE_TYPE).is_empty());
        assert!(hidden(&EMAILS_COMPOSITE_TYPE).is_empty());
        assert!(hidden(&PHONES_COMPOSITE_TYPE).is_empty());
        assert!(hidden(&RICH_TEXT_COMPOSITE_TYPE).is_empty());
    }

    #[test]
    fn no_sub_field_is_an_array() {
        for definition in COMPOSITE_TYPE_DEFINITIONS {
            assert!(
                definition
                    .properties
                    .iter()
                    .all(|property| !property.is_array),
                "{:?}",
                definition.field_type
            );
        }
    }

    #[test]
    fn only_blocknote_is_deprecated_with_upstreams_reason() {
        assert_eq!(
            RICH_TEXT_COMPOSITE_TYPE.properties[0].deprecation_reason,
            Some(RICH_TEXT_BLOCKNOTE_DEPRECATION_REASON)
        );
        assert_eq!(
            RICH_TEXT_BLOCKNOTE_DEPRECATION_REASON,
            "Use markdown or tiptap instead. This value is cleared whenever the field is written in another format."
        );
        for definition in COMPOSITE_TYPE_DEFINITIONS {
            for property in definition.properties {
                if property.name != "blocknote" {
                    assert_eq!(property.deprecation_reason, None);
                }
            }
        }
    }

    #[test]
    fn field_actor_source_round_trips() {
        assert_eq!(FieldActorSource::ALL.len(), 10);
        for source in FieldActorSource::ALL {
            assert_eq!(FieldActorSource::from_code(source.as_str()), Some(*source));
        }
        assert_eq!(FieldActorSource::from_code("CHAT"), None);
    }

    #[test]
    fn actor_source_options_are_lowercase_keys_with_positions() {
        let source = &ACTOR_COMPOSITE_TYPE.properties[0];
        assert_eq!(source.name, "source");
        assert_eq!(source.field_type, FieldType::Select);
        assert!(source.is_required);
        assert_eq!(source.options.len(), FieldActorSource::ALL.len());
        for (option, source) in source.options.iter().zip(FieldActorSource::ALL) {
            assert_eq!(option.value, source.as_str());
            assert_eq!(option.label, source.as_str().to_lowercase());
        }
        for (index, option) in source.options.iter().enumerate() {
            assert_eq!(option.position as usize, index);
        }
    }

    #[test]
    fn currency_codes_match_the_upstream_enum() {
        // 154 members, first and last as in CurrencyCode.ts.
        assert_eq!(CURRENCY_CODES.len(), 154);
        assert_eq!(CURRENCY_CODES.first(), Some(&"AED"));
        assert_eq!(CURRENCY_CODES.last(), Some(&"ZWG"));
        for code in ["USD", "EUR", "CHF", "GBP", "JPY", "XCG"] {
            assert!(is_currency_code(code), "{code}");
        }
        assert!(!is_currency_code("usd"));
        assert!(!is_currency_code(""));
        assert!(!is_currency_code("XXX"));
        // No duplicates.
        let mut sorted = CURRENCY_CODES.to_vec();
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(sorted.len(), CURRENCY_CODES.len());
    }
}
