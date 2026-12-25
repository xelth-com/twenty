//! A change of the data model as an edit of the state (WP-087, 3.2): whole entities, roots and rows put and removed. What is served and
//! what is stored afterwards both come from the state [`State::edited`] makes.

use std::collections::{BTreeMap, BTreeSet};

use crm_views::navigation::rules;
use crm_views::rows::{Kind, Row};
use crm_views::{Effects, Source};
use serde_json::{Map, Value};

use crate::navigation;
use crate::norm::{EntityKey, RootKey, State};
use crate::viewstate::{is_row_root, is_row_type, kind_of, type_of, STORED_KINDS};
use crate::StateError;

const FIELD_GROUP: &str = "ViewFieldGroup";

/// What a change puts and removes. It cascades nothing: everything that goes along is listed.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct StateEdit {
    /// Whole documents in the stored form, an entity in one being `{"$ref": <type>, "id": <id>}`.
    pub put_entities: Vec<(EntityKey, Map<String, Value>)>,
    pub remove_entities: Vec<EntityKey>,
    pub put_roots: Vec<(RootKey, Value)>,
    pub remove_roots: Vec<RootKey>,
    /// Views and menu items: a new one goes behind the last, a stored one keeps its place.
    pub put_rows: Vec<Row>,
    pub remove_rows: Vec<(Kind, String)>,
    /// The collections whose hash moves.
    pub moved: Vec<String>,
    pub texts: Vec<ShownText>,
}

/// What a text of a put entity reads in the other languages.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShownText {
    pub type_name: String,
    pub id: String,
    pub field: String,
    pub shown: Shown,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Shown {
    /// As it is written, in every language.
    AsWritten,
    /// By locale.
    In(BTreeMap<String, String>),
    /// Refused by name in every other language.
    NotKnown,
}

fn wrong(message: String) -> StateError {
    StateError::Stored(format!("edit: {message}"))
}

fn named(key: &EntityKey) -> String {
    format!("{} {}", key.type_name, key.id)
}

fn once<T: Ord>(
    all: impl Iterator<Item = T>,
    name: impl Fn(&T) -> String,
) -> Result<BTreeSet<T>, StateError> {
    let mut seen = BTreeSet::new();
    for one in all {
        if seen.contains(&one) {
            return Err(wrong(format!("{} is put or removed twice", name(&one))));
        }
        seen.insert(one);
    }
    Ok(seen)
}

impl StateEdit {
    fn is_empty(&self) -> bool {
        *self == StateEdit::default()
    }

    fn check(&self) -> Result<(), StateError> {
        let entities = self.put_entities.iter().map(|(key, _)| key);
        for key in once(entities.chain(&self.remove_entities), |key| named(key))? {
            if is_row_type(&key.type_name) {
                return Err(wrong(format!("{} is kept as a row", named(key))));
            }
        }
        let roots = self.put_roots.iter().map(|(key, _)| key);
        for key in once(roots.chain(&self.remove_roots), |key| {
            format!("the root {}({})", key.field, key.args)
        })? {
            if is_row_root(&key.field) || navigation::is_root(&key.field) {
                return Err(wrong(format!(
                    "the root {} is read from the rows",
                    key.field
                )));
            }
        }
        let put = self.put_rows.iter().map(|row| (row.kind(), row.id()));
        let removed = self.remove_rows.iter().map(|(kind, id)| (*kind, &**id));
        for (kind, id) in once(put.chain(removed), |(kind, id)| {
            format!("the {} {id}", kind.name())
        })? {
            if !STORED_KINDS.contains(&kind) {
                return Err(wrong(format!("the {} {id} is an entity", kind.name())));
            }
        }
        once(self.moved.iter(), |collection| {
            format!("the hash of {collection}")
        })?;
        let texts = self.texts.iter();
        let of = |text: &ShownText| (text.type_name.clone(), text.id.clone(), text.field.clone());
        once(texts.map(of), |(type_name, id, field)| {
            format!("the text {type_name}.{field} of {id}")
        })?;
        for text in &self.texts {
            let put = self
                .put_entities
                .iter()
                .find(|(key, _)| key.type_name == text.type_name && key.id == text.id);
            if !put.is_some_and(|(_, doc)| doc.get(&text.field).is_some_and(Value::is_string)) {
                return Err(wrong(format!(
                    "{}.{} of {} is no text that is put",
                    text.type_name, text.field, text.id
                )));
            }
        }
        Ok(())
    }
}

impl State {
    /// The state after an edit, its revision one higher; an edit of nothing gives the state as it is. An edit that would leave the state
    /// naming what it does not hold, or a list with an entity that lacks what the others have, is an error.
    pub fn edited(&self, edit: &StateEdit, source: &mut dyn Source) -> Result<State, StateError> {
        if edit.is_empty() {
            return Ok(self.clone());
        }
        edit.check()?;
        self.has_every_key(edit)?;
        let mut next = self.clone();
        for key in &edit.remove_entities {
            if next.entities.remove(key).is_none() {
                return Err(wrong(format!("{} is not stored", named(key))));
            }
            if key.type_name == FIELD_GROUP {
                for groups in next.views.field_group_order.values_mut() {
                    groups.retain(|id| *id != key.id);
                }
            }
        }
        for (key, doc) in &edit.put_entities {
            if doc.get("id").and_then(Value::as_str) != Some(key.id.as_str()) {
                return Err(wrong(format!(
                    "the document of {} has another id",
                    named(key)
                )));
            }
            let is_new = next.entities.insert(key.clone(), doc.clone()).is_none();
            if key.type_name == FIELD_GROUP && is_new {
                let view = doc.get("viewId").and_then(Value::as_str);
                let view = view.ok_or_else(|| wrong(format!("{} names no view", named(key))))?;
                let groups = next.views.field_group_order.entry(view.into()).or_default();
                groups.push(key.id.clone());
            }
        }
        for key in &edit.remove_roots {
            if next.roots.remove(key).is_none() {
                return Err(wrong(format!(
                    "the root {}({}) is not stored",
                    key.field, key.args
                )));
            }
        }
        next.roots.extend(edit.put_roots.iter().cloned());
        let order = rules().str_list("collections");
        for collection in &edit.moved {
            if !order.contains(collection) && !next.hashes.iter().any(|(c, _)| c == collection) {
                return Err(wrong(format!("there is no collection {collection}")));
            }
            next.list_collection(collection, &order);
        }
        let rows = Effects {
            puts: edit.put_rows.clone(),
            removes: edit.remove_rows.clone(),
            answer: Value::Null,
            frames: Vec::new(),
            hash_moves: edit
                .moved
                .iter()
                .map(|collection| (collection.clone(), source.token()))
                .collect(),
        };
        let mut next = next.apply_effects(&rows)?;
        next.check_links()?;
        next.names_only_what_it_holds(edit)?;
        next.revision = self.revision + 1;
        Ok(next)
    }

    /// A list is refused as not imported as soon as one entity in it lacks an asked key.
    fn has_every_key(&self, edit: &StateEdit) -> Result<(), StateError> {
        let mut shared: BTreeMap<&str, Option<BTreeSet<&str>>> = BTreeMap::new();
        for (key, _) in &edit.put_entities {
            shared.entry(&key.type_name).or_default();
        }
        for (key, doc) in &self.entities {
            let Some(shared) = shared.get_mut(key.type_name.as_str()) else {
                continue;
            };
            match shared {
                Some(keys) => keys.retain(|name| doc.contains_key(*name)),
                None => *shared = Some(doc.keys().map(String::as_str).collect()),
            }
        }
        for (key, doc) in &edit.put_entities {
            let keys = shared.get(key.type_name.as_str()).and_then(Option::as_ref);
            let lacking = keys
                .into_iter()
                .flatten()
                .find(|name| !doc.contains_key(**name));
            if let Some(name) = lacking {
                return Err(wrong(format!(
                    "{} has no `{name}`, which every stored {} has",
                    named(key),
                    key.type_name
                )));
            }
        }
        Ok(())
    }

    /// What is put refers to nothing that is not there, and what stays to nothing that is removed: a reference anywhere in an entity or a
    /// root, or an id in a row.
    fn names_only_what_it_holds(&self, edit: &StateEdit) -> Result<(), StateError> {
        let put: BTreeSet<&EntityKey> = edit.put_entities.iter().map(|(key, _)| key).collect();
        let put_roots: BTreeSet<&RootKey> = edit.put_roots.iter().map(|(key, _)| key).collect();
        let mut removed: BTreeSet<(&str, &str)> = edit
            .remove_entities
            .iter()
            .map(|key| (key.type_name.as_str(), key.id.as_str()))
            .collect();
        for (kind, id) in &edit.remove_rows {
            removed.insert((type_of(*kind), id.as_str()));
            if *kind == Kind::View {
                removed.insert(("MinimalView", id.as_str()));
            }
        }
        let entities = self.entities.iter().map(|(key, doc)| {
            (
                named(key),
                put.contains(key),
                doc.values().collect::<Vec<_>>(),
            )
        });
        let roots = self.roots.iter().map(|(key, value)| {
            let name = format!("the root {}({})", key.field, key.args);
            (name, put_roots.contains(key), vec![value])
        });
        for (name, is_put, values) in entities.chain(roots) {
            let mut refs = Vec::new();
            for value in values {
                refs_in(value, &mut refs);
            }
            let dangling = refs.into_iter().find(|(type_name, id)| {
                removed.contains(&(*type_name, *id)) || (is_put && !self.holds(type_name, id))
            });
            if let Some((type_name, id)) = dangling {
                return Err(wrong(format!(
                    "{name} refers to {type_name} {id}, which is not stored"
                )));
            }
        }
        let mut gone: BTreeSet<&str> = removed.iter().map(|(_, id)| *id).collect();
        // an object is in the state twice, under one id
        for key in self.entities.keys() {
            gone.remove(key.id.as_str());
        }
        for ((kind, id), held) in &self.views.rows {
            let Value::Object(row) = held.row.to_value() else {
                continue;
            };
            let names = row.iter().find(|(key, value)| {
                key.ends_with("Id") && value.as_str().is_some_and(|value| gone.contains(value))
            });
            if let Some((key, _)) = names {
                return Err(wrong(format!(
                    "the {} {id} names under `{key}` what is removed",
                    kind.name()
                )));
            }
        }
        Ok(())
    }

    fn holds(&self, type_name: &str, id: &str) -> bool {
        match kind_of(type_name) {
            Some(kind) => self.views.get(kind, id).is_some(),
            None if type_name == "MinimalView" => self.views.get(Kind::View, id).is_some(),
            None => self.entity(type_name, id).is_some(),
        }
    }
}

fn refs_in<'a>(value: &'a Value, out: &mut Vec<(&'a str, &'a str)>) {
    match value {
        Value::Array(all) => all.iter().for_each(|one| refs_in(one, out)),
        Value::Object(map) => {
            let text = |key: &str| map.get(key).and_then(Value::as_str);
            match (text("$ref"), text("id")) {
                (Some(type_name), Some(id)) => out.push((type_name, id)),
                _ => map.values().for_each(|one| refs_in(one, out)),
            }
        }
        _ => {}
    }
}
