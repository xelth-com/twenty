//! The text a record's search vector is made from, as the generated column of the reference builds it
//! (`workspace-manager/utils/get-ts-vector-column-expression.util.ts`, `is-searchable-subfield.util.ts`).

use serde_json::Value;

use crate::unaccent::unaccent;

/// The types of field a search vector can hold.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SearchFieldType {
    Text,
    Uuid,
    FullName,
    Emails,
    Phones,
    Links,
    Address,
    RichText,
}

impl SearchFieldType {
    /// By the name of the field type in the metadata (`FULL_NAME`).
    pub fn from_name(name: &str) -> Option<Self> {
        Some(match name {
            "TEXT" => SearchFieldType::Text,
            "UUID" => SearchFieldType::Uuid,
            "FULL_NAME" => SearchFieldType::FullName,
            "EMAILS" => SearchFieldType::Emails,
            "PHONES" => SearchFieldType::Phones,
            "LINKS" => SearchFieldType::Links,
            "ADDRESS" => SearchFieldType::Address,
            "RICH_TEXT" => SearchFieldType::RichText,
            _ => return None,
        })
    }

    /// The subfields the vector reads; empty for a field of one column.
    pub fn subfields(self) -> &'static [&'static str] {
        match self {
            SearchFieldType::Text | SearchFieldType::Uuid => &[],
            SearchFieldType::FullName => &["firstName", "lastName"],
            SearchFieldType::Emails => &["primaryEmail", "additionalEmails"],
            SearchFieldType::Phones => &[
                "primaryPhoneNumber",
                "primaryPhoneCallingCode",
                "additionalPhones",
            ],
            SearchFieldType::Links => &["primaryLinkLabel", "primaryLinkUrl", "secondaryLinks"],
            SearchFieldType::Address => &[
                "addressStreet1",
                "addressStreet2",
                "addressCity",
                "addressPostcode",
                "addressState",
                "addressCountry",
            ],
            SearchFieldType::RichText => &["markdown"],
        }
    }
}

/// A value the store holds in a shape its field type does not have.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UnexpectedShape;

fn text_of(value: Option<&Value>) -> Result<Option<&str>, UnexpectedShape> {
    match value {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(text)) => Ok(Some(text)),
        Some(_) => Err(UnexpectedShape),
    }
}

/// `jsonb::text`: `", "` and `": "` between parts, the keys of an object by length and then by bytes.
fn jsonb_text(value: &Value, out: &mut String) {
    match value {
        Value::Array(items) => {
            out.push('[');
            for (index, item) in items.iter().enumerate() {
                if index > 0 {
                    out.push_str(", ");
                }
                jsonb_text(item, out);
            }
            out.push(']');
        }
        Value::Object(map) => {
            let mut entries: Vec<_> = map.iter().collect();
            entries.sort_by(|a, b| (a.0.len(), a.0).cmp(&(b.0.len(), b.0)));
            out.push('{');
            for (index, (key, item)) in entries.into_iter().enumerate() {
                if index > 0 {
                    out.push_str(", ");
                }
                out.push_str(&Value::from(key.as_str()).to_string());
                out.push_str(": ");
                jsonb_text(item, out);
            }
            out.push('}');
        }
        scalar => out.push_str(&scalar.to_string()),
    }
}

/// The text of a list column with its punctuation blanked and the names of its keys taken out.
fn list_text(value: Option<&Value>, keys: &[&str], blanked: &str) -> Option<String> {
    let value = value.filter(|value| !value.is_null())?;
    let mut text = String::new();
    jsonb_text(value, &mut text);
    for key in keys {
        text = text.replace(&format!("\"{key}\": "), "");
    }
    Some(
        text.chars()
            .map(|c| if blanked.contains(c) { ' ' } else { c })
            .collect(),
    )
}

/// The parts of one field's expression; `None` is a null column, which counts as empty text.
fn parts(
    kind: SearchFieldType,
    value: Option<&Value>,
) -> Result<Vec<Option<String>>, UnexpectedShape> {
    let plain = |text: Option<&str>| text.map(unaccent);
    if kind.subfields().is_empty() {
        let text = text_of(value)?;
        return Ok(vec![match kind {
            SearchFieldType::Uuid => text.map(str::to_owned),
            _ => plain(text),
        }]);
    }
    let map = match value {
        None | Some(Value::Null) => None,
        Some(Value::Object(map)) => Some(map),
        Some(_) => return Err(UnexpectedShape),
    };
    let at = |name: &str| map.and_then(|map| map.get(name));
    Ok(match kind {
        SearchFieldType::Emails => {
            let primary = text_of(at("primaryEmail"))?;
            let domain = primary.map(|email| email.split('@').nth(1).unwrap_or(""));
            let others = list_text(at("additionalEmails"), &[], "[]\",");
            let split = others.as_ref().map(|text| text.replace('@', " "));
            vec![
                plain(primary),
                plain(domain),
                plain(others.as_deref()),
                plain(split.as_deref()),
            ]
        }
        SearchFieldType::Phones => {
            let number = text_of(at("primaryPhoneNumber"))?;
            let code = text_of(at("primaryPhoneCallingCode"))?;
            let both = |code: Option<String>| Some(code? + number?);
            vec![
                number.map(str::to_owned),
                code.map(str::to_owned),
                both(code.map(str::to_owned)),
                both(code.map(|code| code.replace('+', ""))),
                both(Some("0".to_owned())),
                list_text(
                    at("additionalPhones"),
                    &["number", "countryCode", "callingCode"],
                    "[]{}\",:",
                ),
            ]
        }
        SearchFieldType::Links => vec![
            plain(text_of(at("primaryLinkLabel"))?),
            plain(text_of(at("primaryLinkUrl"))?),
            plain(list_text(at("secondaryLinks"), &["label", "url"], "[]{}\",:").as_deref()),
        ],
        _ => {
            let mut out = Vec::new();
            for name in kind.subfields() {
                out.push(plain(text_of(at(name))?));
            }
            out
        }
    })
}

/// The text `to_tsvector` is given for a record: its search fields in their order. The value of a composite field is an
/// object of its subfields. An object without a search field has no vector at all; the caller knows that.
pub fn document_text(
    fields: &[(SearchFieldType, Option<&Value>)],
) -> Result<String, UnexpectedShape> {
    let mut out = Vec::new();
    for (kind, value) in fields {
        out.extend(
            parts(*kind, *value)?
                .into_iter()
                .map(Option::unwrap_or_default),
        );
    }
    Ok(out.join(" "))
}
