//! The definitions document - workspace, objects, fields, applications - built from the stored state: the form of the
//! importer's `definitions.json`, which `crm_core::metadata::workspace_from_api_json` and the write setup read
//! (`eck/docs/wp/WP-087-definitions-from-state.md`, 1.4). The only code that knows how definitions lie in the state.
//!
//! The branch fields of a morph relation (its *tails*) are in no `fieldsList`, so they are not in the document yet.

use serde_json::{json, Map, Value};

use crate::norm::State;
use crate::StateError;

/// The keys of `OBJECTS_QUERY` (`crm_core::metadata::api_json`), in its order.
const OBJECT_KEYS: [&str; 8] = [
    "id",
    "universalIdentifier",
    "nameSingular",
    "namePlural",
    "isActive",
    "isSystem",
    "isRemote",
    "applicationId",
];

/// The keys of `FIELDS_QUERY`, in its order.
const FIELD_KEYS: [&str; 15] = [
    "id",
    "universalIdentifier",
    "name",
    "type",
    "isNullable",
    "isUnique",
    "isActive",
    "isSystem",
    "defaultValue",
    "options",
    "settings",
    "morphId",
    "objectMetadataId",
    "relation",
    "morphRelations",
];

const APPLICATION_KEYS: [&str; 3] = ["id", "universalIdentifier", "name"];

const RELATION_ENDS: [&str; 2] = ["targetObjectMetadata", "targetFieldMetadata"];
const MORPH_RELATION_ENDS: [&str; 3] = [
    "sourceFieldMetadata",
    "targetObjectMetadata",
    "targetFieldMetadata",
];

fn wrong(message: String) -> StateError {
    StateError::Stored(format!("definitions: {message}"))
}

/// The value under `key`. One that is not there, or that differs by where it was seen, is an error, never a default.
fn needed<'a>(
    doc: &'a Map<String, Value>,
    key: &str,
    owner: &str,
) -> Result<&'a Value, StateError> {
    let value = doc
        .get(key)
        .ok_or_else(|| wrong(format!("{owner} has no `{key}`")))?;
    if value.get("$variants").is_some() {
        return Err(wrong(format!(
            "{owner} has more than one value for `{key}`"
        )));
    }
    Ok(value)
}

/// The id a reference to an entity of `type_name` holds.
fn ref_id<'a>(value: &'a Value, type_name: &str, owner: &str) -> Result<&'a str, StateError> {
    match (
        value.get("$ref").and_then(Value::as_str),
        value.get("id").and_then(Value::as_str),
    ) {
        (Some(found), Some(id)) if found == type_name => Ok(id),
        _ => Err(wrong(format!("{owner} is no reference to a {type_name}"))),
    }
}

fn list<'a>(value: &'a Value, owner: &str) -> Result<&'a Vec<Value>, StateError> {
    value
        .as_array()
        .ok_or_else(|| wrong(format!("{owner} is no list")))
}

/// A relation as the definitions queries ask for it: its type and the ids at its ends.
fn relation(value: &Value, ends: &[&str], owner: &str) -> Result<Value, StateError> {
    let doc = value
        .as_object()
        .ok_or_else(|| wrong(format!("{owner} is no object")))?;
    let mut out = Map::new();
    out.insert("type".into(), needed(doc, "type", owner)?.clone());
    for end in ends {
        let type_name = if end.ends_with("ObjectMetadata") {
            "Object"
        } else {
            "Field"
        };
        let id = ref_id(
            needed(doc, end, owner)?,
            type_name,
            &format!("{owner}.{end}"),
        )?;
        out.insert((*end).to_owned(), json!({ "id": id }));
    }
    Ok(Value::Object(out))
}

impl State {
    /// `{workspaceId, objects, fields, applications}`: the objects in the order of their listing, the fields by id
    /// descending, the order in which the reference pages `fields` (the order of columns and keys follows from it).
    pub fn definitions_document(&self) -> Result<Value, StateError> {
        let workspace = self.definition_root("currentWorkspace", Map::new())?;
        let workspace_id = ref_id(workspace, "Workspace", "currentWorkspace")?;

        let mut objects = Vec::new();
        let mut fields: Vec<(&str, Value)> = Vec::new();
        for object_id in self.listed_objects()? {
            let owner = format!("Object {object_id}");
            let object = self.definition("Object", object_id)?;
            objects.push(cut(object, &OBJECT_KEYS, &owner)?);
            let listed = list(
                needed(object, "fieldsList", &owner)?,
                &format!("{owner}.fieldsList"),
            )?;
            for field in listed {
                let field_id = ref_id(field, "Field", &format!("{owner}.fieldsList"))?;
                fields.push((field_id, self.field_node(field_id, object_id)?));
            }
        }
        fields.sort_by(|a, b| b.0.cmp(a.0));
        if let Some(twice) = fields.windows(2).find(|pair| pair[0].0 == pair[1].0) {
            return Err(wrong(format!("Field {} is listed twice", twice[0].0)));
        }

        let mut applications = Vec::new();
        for application in list(
            self.definition_root("findManyApplications", Map::new())?,
            "findManyApplications",
        )? {
            let id = ref_id(application, "Application", "findManyApplications")?;
            applications.push(cut(
                self.definition("Application", id)?,
                &APPLICATION_KEYS,
                &format!("Application {id}"),
            )?);
        }

        Ok(json!({
            "workspaceId": workspace_id,
            "objects": objects,
            "fields": fields.into_iter().map(|(_, node)| node).collect::<Vec<_>>(),
            "applications": applications,
        }))
    }

    fn definition_root(&self, field: &str, args: Map<String, Value>) -> Result<&Value, StateError> {
        self.root(field, &args)
            .ok_or_else(|| wrong(format!("the state has no root `{field}`")))
    }

    fn definition(&self, type_name: &str, id: &str) -> Result<&Map<String, Value>, StateError> {
        self.entity(type_name, id)
            .ok_or_else(|| wrong(format!("the state has no {type_name} {id}")))
    }

    /// The ids of the objects as the frontend's listing names them: all of them, on one page.
    fn listed_objects(&self) -> Result<Vec<&str>, StateError> {
        let args = Map::from_iter([("paging".to_owned(), json!({ "first": 1000 }))]);
        let listing = self.definition_root("objects", args)?;
        if listing.pointer("/pageInfo/hasNextPage") != Some(&Value::Bool(false)) {
            return Err(wrong("the listing of the objects is not complete".into()));
        }
        list(
            listing.get("edges").unwrap_or(&Value::Null),
            "objects.edges",
        )?
        .iter()
        .map(|edge| {
            ref_id(
                edge.get("node").unwrap_or(&Value::Null),
                "Object",
                "objects.edges.node",
            )
        })
        .collect()
    }

    fn field_node(&self, field_id: &str, object_id: &str) -> Result<Value, StateError> {
        let owner = format!("Field {field_id}");
        let doc = self.definition("Field", field_id)?;
        let mut out = Map::new();
        for key in FIELD_KEYS {
            let value = match key {
                // the frontend's listing does not ask for it: a field belongs to the object that lists it
                "objectMetadataId" => {
                    if doc.contains_key(key)
                        && needed(doc, key, &owner)?.as_str() != Some(object_id)
                    {
                        return Err(wrong(format!(
                            "{owner} is listed by Object {object_id} and names another `{key}`"
                        )));
                    }
                    Value::from(object_id)
                }
                "relation" => match needed(doc, key, &owner)? {
                    Value::Null => Value::Null,
                    held => relation(held, &RELATION_ENDS, &format!("{owner}.{key}"))?,
                },
                "morphRelations" => match needed(doc, key, &owner)? {
                    Value::Null => Value::Null,
                    held => {
                        let owner = format!("{owner}.{key}");
                        list(held, &owner)?
                            .iter()
                            .map(|entry| relation(entry, &MORPH_RELATION_ENDS, &owner))
                            .collect::<Result<_, _>>()?
                    }
                },
                _ => needed(doc, key, &owner)?.clone(),
            };
            out.insert(key.to_owned(), value);
        }
        Ok(Value::Object(out))
    }
}

/// An entity cut to `keys`, in their order.
fn cut(doc: &Map<String, Value>, keys: &[&str], owner: &str) -> Result<Value, StateError> {
    let mut out = Map::new();
    for key in keys {
        out.insert((*key).to_owned(), needed(doc, key, owner)?.clone());
    }
    Ok(Value::Object(out))
}
