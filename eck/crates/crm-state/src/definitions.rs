//! The definitions document - workspace, objects, fields, applications - built from the stored state: the form of the
//! importer's `definitions.json`, which `crm_core::metadata::workspace_from_api_json` and the write setup read
//! (`eck/docs/wp/WP-087-definitions-from-state.md`, 1.4). The only code that knows how definitions lie in the state.
//!
//! The branch fields of a morph relation (its *tails*) are in no `fieldsList`: they are entities of a type of our own,
//! [`MORPH_TAIL`], kept as the reference's `fields` query answered them.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{json, Map, Value};

use crate::norm::{EntityKey, State};
use crate::StateError;

/// The entity type of a branch field of a morph relation. Nothing refers to one, so no answer changes with it.
pub const MORPH_TAIL: &str = "MorphTail";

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
        for object_id in self.listed_objects()? {
            objects.push(cut(
                self.definition("Object", object_id)?,
                &OBJECT_KEYS,
                &format!("Object {object_id}"),
            )?);
        }
        let mut fields: Vec<(&str, Value)> = Vec::new();
        let listed = self.listed_fields()?;
        for (field_id, object_id) in &listed {
            fields.push((*field_id, self.field_node(field_id, object_id)?));
        }
        let held: BTreeSet<&str> = self.morph_tails().map(|(id, _)| id).collect();
        let named = self.named_tails(&listed)?;
        if let Some((tail, head)) = named.iter().find(|(id, _)| !held.contains(*id)) {
            return Err(wrong(format!(
                "the state has no {MORPH_TAIL} {tail}, a branch of Field {head}"
            )));
        }
        for (id, tail) in self.morph_tails() {
            if !named.contains_key(id) {
                return Err(wrong(format!("no morph relation names {MORPH_TAIL} {id}")));
            }
            fields.push((id, cut(tail, &FIELD_KEYS, &format!("{MORPH_TAIL} {id}"))?));
        }
        fields.sort_by(|a, b| b.0.cmp(a.0));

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

    /// Keeps the branch fields among `nodes`, all the reference's `fields` query gave; returns how many. A node that is
    /// neither listed by an object nor a branch, or one of either that has no node, is an error: the model moved between
    /// the two answers.
    pub fn add_morph_tails(&mut self, nodes: &[Value]) -> Result<usize, StateError> {
        let listed = self.listed_fields()?;
        let named = self.named_tails(&listed)?;
        let mut seen = BTreeSet::new();
        let mut tails = Vec::new();
        for node in nodes {
            let node = node
                .as_object()
                .ok_or_else(|| wrong("`fields` holds a node that is no object".into()))?;
            let id = needed(node, "id", "a node of `fields`")?
                .as_str()
                .ok_or_else(|| wrong("`fields` holds a node whose id is no text".into()))?;
            if !seen.insert(id) {
                return Err(wrong(format!("`fields` holds {id} twice")));
            }
            if named.contains_key(id) {
                cut(node, &FIELD_KEYS, &format!("the branch field {id}"))?;
                let key = EntityKey {
                    type_name: MORPH_TAIL.to_owned(),
                    id: id.to_owned(),
                };
                tails.push((key, node.clone()));
            } else if !listed.contains_key(id) {
                return Err(wrong(format!(
                    "`fields` holds {id}, which no object lists and no morph relation names"
                )));
            }
        }
        if let Some(id) = listed
            .keys()
            .chain(named.keys())
            .find(|id| !seen.contains(*id))
        {
            return Err(wrong(format!("`fields` does not hold the field {id}")));
        }
        let count = tails.len();
        self.entities.extend(tails);
        Ok(count)
    }

    fn morph_tails(&self) -> impl Iterator<Item = (&str, &Map<String, Value>)> {
        self.entities
            .iter()
            .filter(|(key, _)| key.type_name == MORPH_TAIL)
            .map(|(key, doc)| (key.id.as_str(), doc))
    }

    /// The fields the objects list, with the object that lists each.
    fn listed_fields(&self) -> Result<BTreeMap<&str, &str>, StateError> {
        let mut fields = BTreeMap::new();
        for object_id in self.listed_objects()? {
            let owner = format!("Object {object_id}.fieldsList");
            let object = self.definition("Object", object_id)?;
            for field in list(
                needed(object, "fieldsList", &format!("Object {object_id}"))?,
                &owner,
            )? {
                let field_id = ref_id(field, "Field", &owner)?;
                if fields.insert(field_id, object_id).is_some() {
                    return Err(wrong(format!("Field {field_id} is listed twice")));
                }
            }
        }
        Ok(fields)
    }

    /// The branch fields the listed heads name, with the head of each.
    fn named_tails<'a>(
        &'a self,
        listed: &BTreeMap<&'a str, &'a str>,
    ) -> Result<BTreeMap<&'a str, &'a str>, StateError> {
        let mut named = BTreeMap::new();
        for head in listed.keys() {
            let owner = format!("Field {head}");
            let relations = needed(self.definition("Field", head)?, "morphRelations", &owner)?;
            if relations.is_null() {
                continue;
            }
            let owner = format!("{owner}.morphRelations");
            for entry in list(relations, &owner)? {
                let entry = entry
                    .as_object()
                    .ok_or_else(|| wrong(format!("{owner} holds an entry that is no object")))?;
                let source = needed(entry, "sourceFieldMetadata", &owner)?;
                named.insert(ref_id(source, "Field", &owner)?, *head);
            }
        }
        Ok(named)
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
