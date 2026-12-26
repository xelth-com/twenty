//! `targetRecordIdentifier` of a navigation menu item (WP-075): the label and the image of the record it points at, read from the
//! records at every read and every write, as the caller may see them (an event: as nobody in particular). The rule is section 7 of
//! `docs/upstream/23-navigation-writes-observed.md`; what it does not settle is an error here, and the answer refused by name.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use crm_state::norm::State;
use serde_json::{json, Map, Value};

use super::{Callers, Current};

/// An object and a record of it.
pub(super) type Target = (String, String);
pub(super) type Identifiers = HashMap<Target, Value>;

/// Records asked for in one request.
const PAGE: usize = 60;

/// What a caller whose role may not read an object is told of its records; the item then has no identifier.
const DENIED: &str = "Entity performing the request does not have permission";

/// Objects whose identifier is made another way, or depends on the reader in a way that was not settled.
const NOT_SETTLED: [&str; 2] = ["calendarEvent", "inboxThread"];

struct Field {
    name: String,
    kind: String,
}

struct Object {
    singular: String,
    plural: String,
    label: Option<Field>,
    image: Option<Field>,
}

fn text<'v>(doc: &'v Map<String, Value>, key: &str) -> Option<&'v str> {
    doc.get(key).and_then(Value::as_str)
}

fn described(state: &State, object_id: &str) -> Result<Object, String> {
    let doc = state
        .entity("Object", object_id)
        .ok_or("the object of a menu item's record is not in the stored state")?;
    let field = |key: &str| -> Result<Option<Field>, String> {
        let Some(id) = doc.get(key) else {
            return Err(format!("{key} of an object was not imported"));
        };
        let Some(id) = id.as_str() else {
            return Ok(None);
        };
        state
            .entity("Field", id)
            .and_then(|f| {
                Some(Field {
                    name: text(f, "name")?.to_owned(),
                    kind: text(f, "type")?.to_owned(),
                })
            })
            .map(Some)
            .ok_or_else(|| format!("the field of {key} is not in the stored state"))
    };
    let (Some(singular), Some(plural)) = (text(doc, "nameSingular"), text(doc, "namePlural"))
    else {
        return Err("the names of an object were not imported".into());
    };
    let member = singular == "workspaceMember";
    let object = Object {
        singular: singular.to_owned(),
        plural: plural.to_owned(),
        label: field("labelIdentifierFieldMetadataId")?,
        image: if member {
            Some(Field {
                name: "avatarUrl".into(),
                kind: "TEXT".into(),
            })
        } else {
            field("imageIdentifierFieldMetadataId")?
        },
    };
    if NOT_SETTLED.contains(&singular) {
        return Err(format!(
            "the identifier of a {singular} was not settled by the observation"
        ));
    }
    Ok(object)
}

impl Object {
    fn document(&self) -> Result<String, String> {
        let mut fields = vec!["id".to_owned()];
        let mut select = |field: &Field| {
            let selection = match field.kind.as_str() {
                "FULL_NAME" => " { firstName lastName }",
                "LINKS" => " { primaryLinkUrl }",
                "FILES" => " { fileId }",
                "TEXT" | "UUID" => "",
                other => {
                    return Err(format!(
                        "an identifier made of a field of type {other} was not observed"
                    ))
                }
            };
            let asked = format!("{}{selection}", field.name);
            if !fields.contains(&asked) {
                fields.push(asked);
            }
            Ok(())
        };
        self.label.iter().try_for_each(&mut select)?;
        self.image.iter().try_for_each(&mut select)?;
        let filter = self.singular[..1].to_uppercase() + &self.singular[1..];
        Ok(format!(
            "query RecordIdentifiers($filter: {filter}FilterInput, $first: Int) {{ {}(filter: $filter, first: $first) {{ edges {{ node {{ {} }} }} }} }}",
            self.plural,
            fields.join(" ")
        ))
    }

    fn identifier(&self, record: &Value) -> Result<Value, String> {
        let id = record["id"].as_str().unwrap_or_default();
        let value = |f: &Field| record.get(&f.name).cloned().unwrap_or(Value::Null);
        let label = match &self.label {
            None => id.to_owned(),
            Some(f) if f.kind == "FULL_NAME" => {
                let name = value(f);
                let part = |k: &str| name[k].as_str().unwrap_or_default().to_owned();
                let whole = format!("{} {}", part("firstName"), part("lastName"));
                match whole.trim_matches(crm_views::address::is_js_whitespace) {
                    "" => id.to_owned(),
                    name => name.to_owned(),
                }
            }
            Some(f) => match value(f) {
                Value::Null => id.to_owned(),
                Value::String(s) => s,
                other => return Err(format!("the label of a record is {other}")),
            },
        };
        let image = match &self.image {
            None => None,
            Some(f) => match (f.kind.as_str(), value(f)) {
                (_, Value::Null) => None,
                ("LINKS", link) => favicon(link["primaryLinkUrl"].as_str().unwrap_or_default()),
                ("FILES", files) if files[0]["fileId"].as_str().is_none_or(str::is_empty) => None,
                ("TEXT", Value::String(s)) if s.is_empty() => None,
                ("TEXT", _) if self.singular != "workspaceMember" => None,
                _ => {
                    return Err(
                        "the signed address of a stored picture was not settled by the observation"
                            .into(),
                    )
                }
            },
        };
        Ok(json!({"id": id, "labelIdentifier": label, "imageIdentifier": image}))
    }
}

/// The icon of the host an address names.
fn favicon(address: &str) -> Option<String> {
    let address = address.trim_matches(crm_views::address::is_js_whitespace);
    if address.is_empty() {
        return None;
    }
    let scheme = address
        .split_once("://")
        .map(|(scheme, _)| scheme.to_ascii_lowercase());
    let whole = match scheme.as_deref() {
        Some("http" | "https") => address.to_owned(),
        _ => format!("https://{address}"),
    };
    let url = reqwest::Url::parse(&whole).ok()?;
    let host = url.host_str()?;
    let host = host.strip_prefix("www.").unwrap_or(host);
    (!host.is_empty()).then(|| format!("https://twenty-icons.com/{host}"))
}

/// The identifiers of `targets`, null for a record that is not there or that the caller may not read. Without `as_caller`: as events
/// carry them, which nobody is asked for. The records are read by the model of `current`; the objects are described by `state`,
/// which is that of `current` or what a view write makes of it.
pub(super) async fn read(
    current: &Current,
    state: &State,
    targets: BTreeSet<Target>,
    callers: &dyn Callers,
    as_caller: bool,
) -> Result<Identifiers, String> {
    let mut by_object: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut found = Identifiers::new();
    for (object, record) in targets {
        by_object.entry(object).or_default().push(record);
    }
    for (object_id, records) in by_object {
        let object = described(state, &object_id)?;
        let document = object.document()?;
        for page in records.chunks(PAGE) {
            let body = json!({"operationName": "RecordIdentifiers", "query": document,
                "variables": {"filter": {"id": {"in": page}}, "first": PAGE}});
            let answer = callers.records(current, &body, as_caller).await?;
            if answer["errors"][0]["message"] == DENIED {
                let hidden = page.iter().map(|r| (object_id.clone(), r.clone()));
                found.extend(hidden.map(|target| (target, Value::Null)));
                continue;
            }
            let edges = answer["data"][&object.plural]["edges"].as_array();
            let edges = edges.filter(|_| answer.get("errors").is_none()).ok_or(
                "the records that navigation menu items point at could not be read as this caller",
            )?;
            for record in page {
                let node = edges
                    .iter()
                    .map(|e| &e["node"])
                    .find(|n| n["id"].as_str() == Some(record));
                let identifier = node.map_or(Ok(Value::Null), |n| object.identifier(n))?;
                found.insert((object_id.clone(), record.clone()), identifier);
            }
        }
    }
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_icon_is_that_of_the_host() {
        for (address, host) in [
            ("https://www.example.com/a/b", Some("example.com")),
            ("example.org", Some("example.org")),
            ("  example.net ", Some("example.net")),
            ("https://b\u{fc}cher.example", Some("xn--bcher-kva.example")),
            ("", None),
        ] {
            let icon = host.map(|h| format!("https://twenty-icons.com/{h}"));
            assert_eq!(favicon(address), icon, "{address}");
        }
    }
}
