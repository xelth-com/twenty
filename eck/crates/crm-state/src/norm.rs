//! The normaliser: an answer, walked with its query and the schema beside it, becomes entities
//! stored once and roots that refer to them.
//!
//! * An object whose type has an `id` field and which carries an `id` is an **entity**, kept under
//!   (type name, id) with its fields. A field that holds an entity holds `{"$ref": <type>, "id":
//!   <id>}` instead; a list of entities holds a list of those, in the answer's order. An object that
//!   is not an entity is **embedded**: stored in place, with the entities inside it as references;
//!   when the declared type is a union or an interface it carries `__typename`.
//! * The same entity met again is merged field by field. Two sightings of one field that agree
//!   (an embedded object that one sighting selected more of than the other counts as agreeing) are
//!   one value. Two that disagree are a [`Conflict`], reported with both paths and never resolved
//!   silently: the field is then stored as `{"$variants": [{"paths": [...], "value": ...}, ...]}`,
//!   one variant per distinct value with every path (the field names from the root field down to the
//!   entity) at which it was seen, and the reader serves the field only at a path it was seen at.
//! * A **root** is a root query field with its arguments in canonical form, and the top of the
//!   answer as a reference, a list of references or an embedded value.
//!
//! A field asked with arguments is stored under `name(<canonical arguments>)`
//! ([`crate::query::field_key`]), so the first ten fields of an object that the default paging
//! gives and any other page are not mistaken for one another.

use std::collections::BTreeMap;

use serde_json::{json, Map, Value};

use crate::query::{
    self, collect_fields, field_key, key_field_name, pick_operation, resolve_args, OpKind,
};
use crate::schema::{Kind, Schema, TypeRef};
use crate::{canonical, StateError};

/// (type name, id).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct EntityKey {
    pub type_name: String,
    pub id: String,
}

/// A root query field with its arguments as canonical JSON text (`{}` for none).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct RootKey {
    pub field: String,
    pub args: String,
}

/// Two sightings of one field of one entity that disagree.
#[derive(Debug, Clone, PartialEq)]
pub struct Conflict {
    /// `Query` and the root field's name for a root that was met twice with different tops.
    pub type_name: String,
    pub id: String,
    pub field: String,
    pub first_path: String,
    pub second_path: String,
    pub first: Value,
    pub second: Value,
}

/// Two answers that list the rows of one table in orders that cannot both hold. Not a [`Conflict`] and not a stop: the order
/// of a view's children and of the views is not contract (decision after WP-064 stage 2b-3b); the order `FindAllViews` shows is
/// taken, and each answer that disagrees with it is counted here. Found at an import; never stored.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OrderContradiction {
    /// The row type whose table is listed (`View`, `ViewField`, ...).
    pub type_name: String,
    /// The answer that disagrees with the order taken: `MinimalMetadata.views`, `getViewFilters`, `the viewFields of view <id>`.
    pub source: String,
    /// The rows of that answer the table has.
    pub rows: usize,
    /// The neighbouring pairs of that answer that the order taken puts the other way round.
    pub inversions: usize,
}

/// What the normaliser made: the entities and the roots - and the views, which are not entities but flat rows
/// ([`crate::viewstate`]) - and the stored hash tokens and the revision.
#[derive(Debug, Clone, Default)]
pub struct State {
    /// Every entity except the six view types, `MinimalView` and `NavigationMenuItem`, which are read from [`State::views`].
    pub entities: BTreeMap<EntityKey, Map<String, Value>>,
    /// Every root except the ones listing view rows, and `minimalMetadata` without its `views` and `collectionHashes`.
    pub roots: BTreeMap<RootKey, Value>,
    /// The view, its children, and what is not in a row but is part of the views.
    pub views: crate::viewstate::ViewState,
    /// `MinimalMetadata.collectionHashes`: (collection name, token) in the reference's order. A write replaces tokens.
    pub hashes: Vec<(String, String)>,
    /// One more for every applied write.
    pub revision: u64,
    /// The order contradictions an import met (see [`OrderContradiction`]); empty for a state that is loaded.
    pub order_contradictions: Vec<OrderContradiction>,
}

impl State {
    pub fn entity(&self, type_name: &str, id: &str) -> Option<&Map<String, Value>> {
        self.entities.get(&EntityKey {
            type_name: type_name.to_string(),
            id: id.to_string(),
        })
    }

    pub fn root(&self, field: &str, args: &Map<String, Value>) -> Option<&Value> {
        self.roots.get(&RootKey {
            field: field.to_string(),
            args: canonical(&Value::Object(args.clone())),
        })
    }

    /// Entities per type name.
    pub fn entity_counts(&self) -> BTreeMap<String, usize> {
        let mut out = BTreeMap::new();
        for k in self.entities.keys() {
            *out.entry(k.type_name.clone()).or_insert(0) += 1;
        }
        out
    }

    /// The text an entity is stored as.
    pub fn entity_text(doc: &Map<String, Value>) -> String {
        Value::Object(doc.clone()).to_string()
    }

    /// From stored rows: entities as (type, id, text) and roots as (field, canonical arguments, text).
    pub fn from_rows(
        entities: impl IntoIterator<Item = (String, String, String)>,
        roots: impl IntoIterator<Item = (String, String, String)>,
    ) -> Result<State, StateError> {
        let mut st = State::default();
        for (t, id, text) in entities {
            match serde_json::from_str::<Value>(&text) {
                Ok(Value::Object(m)) => {
                    st.entities.insert(EntityKey { type_name: t, id }, m);
                }
                _ => {
                    return Err(StateError::Stored(format!(
                        "entity {t}:{id} is not an object"
                    )))
                }
            }
        }
        for (f, a, text) in roots {
            let v = serde_json::from_str::<Value>(&text)
                .map_err(|e| StateError::Stored(format!("root {f}({a}): {e}")))?;
            st.roots.insert(RootKey { field: f, args: a }, v);
        }
        Ok(st)
    }
}

struct Group {
    value: Value,
    paths: Vec<String>,
}

/// Collects answers and makes a [`State`] of them.
pub struct Normaliser<'s> {
    schema: &'s Schema,
    entities: BTreeMap<EntityKey, BTreeMap<String, Vec<Group>>>,
    roots: BTreeMap<RootKey, Value>,
    conflicts: Vec<Conflict>,
    /// The flat rows of the REST list routes (doc 14 section 6), by kind: the base of the view rows.
    rest: BTreeMap<crm_views::rows::Kind, Vec<Map<String, Value>>>,
}

struct Ctx<'d> {
    fragments: std::collections::HashMap<&'d str, &'d query::FragDef>,
    variables: Map<String, Value>,
}

impl<'s> Normaliser<'s> {
    pub fn new(schema: &'s Schema) -> Self {
        Normaliser {
            schema,
            entities: BTreeMap::new(),
            roots: BTreeMap::new(),
            conflicts: Vec::new(),
            rest: BTreeMap::new(),
        }
    }

    /// Take the flat rows a REST list route answered (`GET /rest/metadata/views`, `viewFields`, ... all pages) for one kind of
    /// view row. The REST row is the base of the view row; see [`crate::viewimport`]. Only the six kinds of rows have a list.
    pub fn ingest_rest(
        &mut self,
        kind: crm_views::rows::Kind,
        rows: &[Value],
    ) -> Result<(), StateError> {
        if !crate::viewstate::KINDS.contains(&kind) {
            return Err(StateError::Ingest(format!(
                "{} has no REST list that is imported",
                kind.name()
            )));
        }
        let slot = self.rest.entry(kind).or_default();
        for r in rows {
            let Value::Object(m) = r else {
                return Err(StateError::Ingest(format!(
                    "a REST {} row is not an object",
                    kind.name()
                )));
            };
            let Some(Value::String(id)) = m.get("id") else {
                return Err(StateError::Ingest(format!(
                    "a REST {} row has no id",
                    kind.name()
                )));
            };
            if slot
                .iter()
                .any(|x| x.get("id").and_then(Value::as_str) == Some(id.as_str()))
            {
                return Err(StateError::Ingest(format!(
                    "the REST {} {id} is listed twice",
                    kind.name()
                )));
            }
            slot.push(m.clone());
        }
        Ok(())
    }

    /// Take the answer to `query` (`response` is the whole `{"data": ...}` body). An answer with
    /// errors is not normalised.
    pub fn ingest_response(
        &mut self,
        query_text: &str,
        operation_name: Option<&str>,
        variables: &Value,
        response: &Value,
    ) -> Result<(), StateError> {
        if response.get("errors").is_some_and(|e| !e.is_null()) {
            return Err(StateError::Ingest("the answer has errors".into()));
        }
        let data = response
            .get("data")
            .ok_or_else(|| StateError::Ingest("the answer has no data".into()))?;
        self.ingest(query_text, operation_name, variables, data)
    }

    /// Take `data`, the answer to `query`.
    pub fn ingest(
        &mut self,
        query_text: &str,
        operation_name: Option<&str>,
        variables: &Value,
        data: &Value,
    ) -> Result<(), StateError> {
        let doc = query::parse(query_text).map_err(|e| StateError::Ingest(e.to_string()))?;
        let op =
            pick_operation(&doc, operation_name).map_err(|e| StateError::Ingest(e.to_string()))?;
        if op.kind != OpKind::Query {
            return Err(StateError::Ingest("not a query".into()));
        }
        let vars = query::effective_variables(&op, variables)
            .map_err(|e| StateError::Ingest(e.to_string()))?;
        let ctx = Ctx {
            fragments: op.fragments.clone(),
            variables: vars,
        };
        let schema = self.schema;
        let roots = collect_fields(schema, &ctx.fragments, &[op.selection], &schema.query)
            .map_err(|e| StateError::Ingest(e.to_string()))?;
        let data = data
            .as_object()
            .ok_or_else(|| StateError::Ingest("data is not an object".into()))?;
        for c in roots {
            if c.name == "__typename" {
                continue;
            }
            let fdef = schema
                .field(&schema.query, &c.name)
                .ok_or_else(|| StateError::Ingest(format!("Query has no field {}", c.name)))?;
            let args = resolve_args(&c.field.arguments, &ctx.variables)
                .map_err(|e| StateError::Ingest(e.to_string()))?;
            let answer = data
                .get(&c.name)
                .ok_or_else(|| StateError::Ingest(format!("the answer has no {}", c.name)))?;
            let mut path = vec![c.name.clone()];
            let stored = self.ingest_value(&ctx, &fdef.ty, &c.selections, answer, &mut path)?;
            self.add_root(
                RootKey {
                    field: c.name.clone(),
                    args: canonical(&Value::Object(args)),
                },
                &fdef.ty,
                stored,
            );
        }
        Ok(())
    }

    /// The ids of the entities of a type seen so far, in order.
    pub fn entity_ids(&self, type_name: &str) -> Vec<String> {
        self.entities
            .keys()
            .filter(|k| k.type_name == type_name)
            .map(|k| k.id.clone())
            .collect()
    }

    /// The texts of the fields the reference translates, as this pass saw them, for [`crate::locale::LocaleTexts::from_passes`]. A field
    /// seen with two texts has no one translation: an error that names it.
    pub fn seen_texts(
        &self,
        config: &crate::config::Config,
    ) -> Result<crate::locale::SeenTexts, StateError> {
        let mut out = crate::locale::SeenTexts::new();
        for (key, fields) in &self.entities {
            for (field, groups) in fields {
                if !config.is_translated(&key.type_name, field) {
                    continue;
                }
                let text = match groups.as_slice() {
                    [one] => one.value.as_str().map(str::to_string),
                    _ => {
                        return Err(StateError::Ingest(format!(
                            "{}.{field} of {} reads differently by where it is reached",
                            key.type_name, key.id
                        )))
                    }
                };
                out.entry((key.type_name.clone(), key.id.clone()))
                    .or_default()
                    .insert(field.clone(), text);
            }
        }
        Ok(out)
    }

    pub fn conflicts(&self) -> &[Conflict] {
        &self.conflicts
    }

    pub fn entity_count(&self) -> usize {
        self.entities.len()
    }

    /// The state, and the conflicts met - or the reason the import of the views stops (a view row that does not fit its
    /// type, a row only one source has, a list that was never selected: see [`crate::viewimport`]).
    pub fn finish(self) -> Result<(State, Vec<Conflict>), StateError> {
        let mut st = State {
            entities: BTreeMap::new(),
            roots: self.roots,
            ..State::default()
        };
        for (key, fields) in self.entities {
            let mut doc = Map::new();
            for (name, mut groups) in fields {
                if groups.len() == 1 {
                    doc.insert(name, groups.pop().map(|g| g.value).unwrap_or(Value::Null));
                } else {
                    for g in &mut groups {
                        g.paths.sort();
                    }
                    groups.sort_by(|a, b| a.paths.cmp(&b.paths));
                    let variants: Vec<Value> = groups
                        .into_iter()
                        .map(|g| json!({"paths": g.paths, "value": g.value}))
                        .collect();
                    doc.insert(name, json!({ "$variants": variants }));
                }
            }
            st.entities.insert(key, doc);
        }
        let mut conflicts = self.conflicts;
        crate::viewimport::extract(&mut st, &self.rest, &mut conflicts)?;
        Ok((st, conflicts))
    }

    fn add_root(&mut self, key: RootKey, ty: &TypeRef, stored: Value) {
        match self.roots.get(&key) {
            None => {
                self.roots.insert(key, stored);
            }
            Some(old) => match merge(self.schema, ty, old, &stored) {
                Some(m) => {
                    self.roots.insert(key, m);
                }
                None => self.conflicts.push(Conflict {
                    type_name: "Query".into(),
                    id: key.args.clone(),
                    field: key.field.clone(),
                    first_path: key.field.clone(),
                    second_path: key.field.clone(),
                    first: old.clone(),
                    second: stored,
                }),
            },
        }
    }

    fn ingest_value<'d>(
        &mut self,
        ctx: &Ctx<'d>,
        ty: &TypeRef,
        sels: &[&'d query::Sel],
        answer: &Value,
        path: &mut Vec<String>,
    ) -> Result<Value, StateError> {
        match ty {
            TypeRef::NonNull(t) => self.ingest_value(ctx, t, sels, answer, path),
            _ if answer.is_null() => Ok(Value::Null),
            TypeRef::List(t) => {
                let items = answer.as_array().ok_or_else(|| {
                    StateError::Ingest(format!(
                        "{}: a list expected at {}",
                        ty.render(),
                        path.join("/")
                    ))
                })?;
                let mut out = Vec::with_capacity(items.len());
                for i in items {
                    out.push(self.ingest_value(ctx, t, sels, i, path)?);
                }
                Ok(Value::Array(out))
            }
            TypeRef::Named(name) => match self.schema.kind(name) {
                Some(k) if k.is_composite() => self.ingest_object(ctx, name, k, sels, answer, path),
                Some(_) => Ok(answer.clone()),
                None => Err(StateError::Ingest(format!("unknown type {name}"))),
            },
        }
    }

    fn ingest_object<'d>(
        &mut self,
        ctx: &Ctx<'d>,
        declared: &str,
        kind: Kind,
        sels: &[&'d query::Sel],
        answer: &Value,
        path: &mut Vec<String>,
    ) -> Result<Value, StateError> {
        let obj = answer.as_object().ok_or_else(|| {
            StateError::Ingest(format!(
                "an object of {declared} expected at {}",
                path.join("/")
            ))
        })?;
        let concrete: String = if kind == Kind::Object {
            declared.to_string()
        } else {
            obj.get("__typename")
                .and_then(Value::as_str)
                .ok_or_else(|| {
                    StateError::Ingest(format!(
                        "{declared} at {} needs __typename in the answer",
                        path.join("/")
                    ))
                })?
                .to_string()
        };
        let schema = self.schema;
        let collected = collect_fields(schema, &ctx.fragments, sels, &concrete)
            .map_err(|e| StateError::Ingest(e.to_string()))?;
        let mut stored_fields: Vec<(String, Value)> = Vec::new();
        let here = path.join("/");
        for c in &collected {
            if c.name == "__typename" {
                continue;
            }
            let fdef = schema
                .field(&concrete, &c.name)
                .ok_or_else(|| StateError::Ingest(format!("{concrete} has no field {}", c.name)))?;
            let args = resolve_args(&c.field.arguments, &ctx.variables)
                .map_err(|e| StateError::Ingest(e.to_string()))?;
            let key = field_key(&c.name, &args);
            let answered = obj.get(&c.name).ok_or_else(|| {
                StateError::Ingest(format!(
                    "the answer has no {} of {concrete} at {here}",
                    c.name
                ))
            })?;
            path.push(key.clone());
            let stored = self.ingest_value(ctx, &fdef.ty, &c.selections, answered, path);
            path.pop();
            stored_fields.push((key, stored?));
        }
        let id = obj
            .get("id")
            .filter(|v| !v.is_null() && collected.iter().any(|c| c.name == "id"))
            .filter(|_| schema.field(&concrete, "id").is_some());
        if let Some(id) = id {
            let id = match id {
                Value::String(s) => s.clone(),
                other => other.to_string(),
            };
            let key = EntityKey {
                type_name: concrete.clone(),
                id: id.clone(),
            };
            for (field_key, value) in stored_fields {
                let name = key_field_name(&field_key);
                let ty = schema
                    .field(&concrete, name)
                    .map(|f| f.ty.clone())
                    .ok_or_else(|| StateError::Ingest(format!("{concrete} has no field {name}")))?;
                self.add_field(&key, field_key, &ty, value, &here);
            }
            self.entities.entry(key).or_default();
            Ok(json!({"$ref": concrete, "id": id}))
        } else {
            let mut m = Map::new();
            for (k, v) in stored_fields {
                m.insert(k, v);
            }
            if kind != Kind::Object {
                m.insert("__typename".into(), Value::String(concrete));
            }
            Ok(Value::Object(m))
        }
    }

    fn add_field(
        &mut self,
        entity: &EntityKey,
        field_key: String,
        ty: &TypeRef,
        value: Value,
        path: &str,
    ) {
        let schema = self.schema;
        let groups = self
            .entities
            .entry(entity.clone())
            .or_default()
            .entry(field_key.clone())
            .or_default();
        for g in groups.iter_mut() {
            if let Some(m) = merge(schema, ty, &g.value, &value) {
                g.value = m;
                if !g.paths.iter().any(|p| p == path) {
                    g.paths.push(path.to_string());
                }
                return;
            }
        }
        if let Some(first) = groups.first() {
            self.conflicts.push(Conflict {
                type_name: entity.type_name.clone(),
                id: entity.id.clone(),
                field: field_key,
                first_path: first.paths.first().cloned().unwrap_or_default(),
                second_path: path.to_string(),
                first: first.value.clone(),
                second: value.clone(),
            });
        }
        groups.push(Group {
            value,
            paths: vec![path.to_string()],
        });
    }
}

/// Merge two sightings of one value of type `ty`, or `None` when they disagree. Objects of a
/// GraphQL type merge key by key (one sighting may have selected more of them); a scalar, an enum
/// and a JSON value agree only when equal; lists agree when they are as long and agree item by item;
/// references agree when equal.
pub fn merge(schema: &Schema, ty: &TypeRef, a: &Value, b: &Value) -> Option<Value> {
    match ty {
        TypeRef::NonNull(t) => merge(schema, t, a, b),
        _ if a.is_null() || b.is_null() => (a.is_null() && b.is_null()).then(|| Value::Null),
        TypeRef::List(t) => {
            let (x, y) = (a.as_array()?, b.as_array()?);
            if x.len() != y.len() {
                return None;
            }
            let mut out = Vec::with_capacity(x.len());
            for (p, q) in x.iter().zip(y) {
                out.push(merge(schema, t, p, q)?);
            }
            Some(Value::Array(out))
        }
        TypeRef::Named(name) => {
            if !schema.kind(name).is_some_and(Kind::is_composite) {
                return (a == b).then(|| a.clone());
            }
            let (x, y) = (a.as_object()?, b.as_object()?);
            if x.contains_key("$ref") || y.contains_key("$ref") {
                return (a == b).then(|| a.clone());
            }
            let concrete = match (x.get("__typename"), y.get("__typename")) {
                (Some(p), Some(q)) if p == q => p.as_str()?.to_string(),
                (None, None) => name.clone(),
                _ => return None,
            };
            let mut out = x.clone();
            for (k, v) in y {
                match x.get(k) {
                    None => {
                        out.insert(k.clone(), v.clone());
                    }
                    Some(w) if k == "__typename" => {
                        if w != v {
                            return None;
                        }
                    }
                    Some(w) => {
                        let fty = &schema.field(&concrete, key_field_name(k))?.ty;
                        out.insert(k.clone(), merge(schema, fty, w, v)?);
                    }
                }
            }
            Some(Value::Object(out))
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub(crate) fn schema() -> Schema {
        let obj = |name: &str, fields: Value| json!({"kind": "OBJECT", "name": name, "fields": fields, "possibleTypes": null});
        let f = |name: &str, ty: Value| json!({"name": name, "args": [], "type": ty});
        let named = |n: &str, k: &str| json!({"kind": k, "name": n, "ofType": null});
        let non_null = |t: Value| json!({"kind": "NON_NULL", "name": null, "ofType": t});
        let list = |t: Value| json!({"kind": "LIST", "name": null, "ofType": t});
        Schema::from_introspection(&json!({"data": {"__schema": {
            "queryType": {"name": "Query"}, "mutationType": null, "subscriptionType": null,
            "types": [
                obj("Query", json!([
                    f("items", non_null(list(non_null(named("Item", "OBJECT"))))),
                    f("item", named("Item", "OBJECT")),
                    f("mixed", list(named("Shape", "UNION"))),
                ])),
                obj("Item", json!([
                    f("id", non_null(named("ID", "SCALAR"))),
                    f("name", named("String", "SCALAR")),
                    f("settings", named("JSON", "SCALAR")),
                    f("owner", named("Owner", "OBJECT")),
                    f("parts", list(non_null(named("Part", "OBJECT")))),
                    f("box", named("Box", "OBJECT")),
                ])),
                obj("Owner", json!([f("id", non_null(named("ID", "SCALAR"))), f("label", named("String", "SCALAR")), f("items", list(named("Item", "OBJECT")))])),
                obj("Part", json!([f("id", non_null(named("ID", "SCALAR"))), f("n", named("Int", "SCALAR"))])),
                obj("Box", json!([f("w", named("Int", "SCALAR")), f("h", named("Int", "SCALAR")), f("part", named("Part", "OBJECT"))])),
                obj("Circle", json!([f("r", named("Int", "SCALAR"))])),
                obj("Square", json!([f("side", named("Int", "SCALAR"))])),
                json!({"kind": "UNION", "name": "Shape", "fields": null, "possibleTypes": [{"name": "Circle"}, {"name": "Square"}]}),
                json!({"kind": "SCALAR", "name": "String"}), json!({"kind": "SCALAR", "name": "ID"}),
                json!({"kind": "SCALAR", "name": "Int"}), json!({"kind": "SCALAR", "name": "JSON"}),
            ]}}}))
        .unwrap()
    }

    const Q: &str = "query Q { items { id name settings owner { id label } parts { id n } box { w part { id n } } } item { id name } mixed { __typename ... on Circle { r } ... on Square { side } } }";

    fn answer() -> Value {
        json!({"data": {
            "items": [
                {"id": "i1", "name": "one", "settings": {"b": 1, "a": {"y": 1, "x": 2}}, "owner": {"id": "o1", "label": "L"}, "parts": [{"id": "p1", "n": 1}, {"id": "p2", "n": 2}], "box": {"w": 3, "part": {"id": "p1", "n": 1}}},
                {"id": "i2", "name": null, "settings": null, "owner": null, "parts": [], "box": null}
            ],
            "item": {"id": "i1", "name": "one"},
            "mixed": [{"__typename": "Circle", "r": 5}, {"__typename": "Square", "side": 2}, null]
        }})
    }

    #[test]
    fn entities_are_stored_once_and_the_roots_refer_to_them() {
        let sch = schema();
        let mut n = Normaliser::new(&sch);
        n.ingest_response(Q, None, &Value::Null, &answer()).unwrap();
        let (st, conflicts) = n.finish().unwrap();
        assert!(conflicts.is_empty(), "{conflicts:?}");
        let counts = st.entity_counts();
        assert_eq!(counts.get("Item"), Some(&2));
        assert_eq!(counts.get("Owner"), Some(&1));
        assert_eq!(counts.get("Part"), Some(&2));
        // the embedded Box is in place, with the Part in it as a reference
        let i1 = st.entity("Item", "i1").unwrap();
        assert_eq!(
            i1["box"],
            json!({"w": 3, "part": {"$ref": "Part", "id": "p1"}})
        );
        assert_eq!(i1["owner"], json!({"$ref": "Owner", "id": "o1"}));
        // the JSON value keeps its own key order
        assert_eq!(i1["settings"].to_string(), r#"{"b":1,"a":{"y":1,"x":2}}"#);
        let items = st.root("items", &Map::new()).unwrap();
        assert_eq!(
            items,
            &json!([{"$ref": "Item", "id": "i1"}, {"$ref": "Item", "id": "i2"}])
        );
        // a union member is embedded with its type name
        assert_eq!(
            st.root("mixed", &Map::new()).unwrap(),
            &json!([{"r": 5, "__typename": "Circle"}, {"side": 2, "__typename": "Square"}, null])
        );
    }

    #[test]
    fn a_sighting_that_selected_more_of_an_embedded_object_is_not_a_conflict() {
        let sch = schema();
        let mut n = Normaliser::new(&sch);
        n.ingest_response(
            "{ item { id box { w } } }",
            None,
            &Value::Null,
            &json!({"data": {"item": {"id": "i1", "box": {"w": 1}}}}),
        )
        .unwrap();
        n.ingest_response(
            "{ item { id box { h } } }",
            None,
            &Value::Null,
            &json!({"data": {"item": {"id": "i1", "box": {"h": 2}}}}),
        )
        .unwrap();
        let (st, conflicts) = n.finish().unwrap();
        assert!(conflicts.is_empty());
        assert_eq!(
            st.entity("Item", "i1").unwrap()["box"],
            json!({"w": 1, "h": 2})
        );
    }

    #[test]
    fn a_disagreement_is_reported_with_both_paths_and_stored_as_variants() {
        let sch = schema();
        let mut n = Normaliser::new(&sch);
        n.ingest_response(
            "{ item { id name } }",
            None,
            &Value::Null,
            &json!({"data": {"item": {"id": "i1", "name": "one"}}}),
        )
        .unwrap();
        n.ingest_response(
            "{ items { id name } }",
            None,
            &Value::Null,
            &json!({"data": {"items": [{"id": "i1", "name": "uno"}]}}),
        )
        .unwrap();
        n.ingest_response(
            "{ items { id name } }",
            None,
            &Value::Null,
            &json!({"data": {"items": [{"id": "i1", "name": "one"}]}}),
        )
        .unwrap();
        let (st, conflicts) = n.finish().unwrap();
        assert_eq!(conflicts.len(), 1);
        let c = &conflicts[0];
        assert_eq!(
            (c.type_name.as_str(), c.id.as_str(), c.field.as_str()),
            ("Item", "i1", "name")
        );
        assert_eq!(
            (c.first_path.as_str(), c.second_path.as_str()),
            ("item", "items")
        );
        assert_eq!(
            st.entity("Item", "i1").unwrap()["name"],
            json!({"$variants": [
                {"paths": ["item", "items"], "value": "one"},
                {"paths": ["items"], "value": "uno"},
            ]})
        );
    }

    #[test]
    fn a_json_value_does_not_merge_like_an_object() {
        let sch = schema();
        let mut n = Normaliser::new(&sch);
        n.ingest_response(
            "{ item { id settings } }",
            None,
            &Value::Null,
            &json!({"data": {"item": {"id": "i1", "settings": {"a": 1}}}}),
        )
        .unwrap();
        n.ingest_response(
            "{ items { id settings } }",
            None,
            &Value::Null,
            &json!({"data": {"items": [{"id": "i1", "settings": {"a": 1, "b": 2}}]}}),
        )
        .unwrap();
        let (_, conflicts) = n.finish().unwrap();
        assert_eq!(conflicts.len(), 1);
    }

    #[test]
    fn a_field_with_arguments_is_stored_under_its_own_key() {
        let sch = schema();
        // `Owner.items` has no declared arguments in the test schema, so only the key helper is exercised here
        let mut args = Map::new();
        args.insert("paging".into(), json!({"first": 10}));
        assert_eq!(
            field_key("items", &args),
            r#"items({"paging":{"first":10}})"#
        );
        assert_eq!(key_field_name(&field_key("items", &args)), "items");
        let _ = sch;
    }

    #[test]
    fn rows_round_trip() {
        let sch = schema();
        let mut n = Normaliser::new(&sch);
        n.ingest_response(Q, None, &Value::Null, &answer()).unwrap();
        let (st, _) = n.finish().unwrap();
        let entities: Vec<_> = st
            .entities
            .iter()
            .map(|(k, d)| (k.type_name.clone(), k.id.clone(), State::entity_text(d)))
            .collect();
        let roots: Vec<_> = st
            .roots
            .iter()
            .map(|(k, v)| (k.field.clone(), k.args.clone(), v.to_string()))
            .collect();
        let back = State::from_rows(entities, roots).unwrap();
        assert_eq!(back.entities.len(), st.entities.len());
        for (k, d) in &st.entities {
            assert_eq!(
                back.entities[k].iter().collect::<Vec<_>>(),
                d.iter().collect::<Vec<_>>()
            );
        }
        assert_eq!(back.roots, st.roots);
    }
}
