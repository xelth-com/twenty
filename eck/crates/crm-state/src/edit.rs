//! A change of the data model as an edit of the state (WP-087, 3.2): whole entities, roots and rows put and removed. What is served and
//! what is stored afterwards both come from the state [`State::edited`] makes.

use std::collections::{BTreeMap, BTreeSet};

use crm_views::navigation::rules;
use crm_views::rows::{Kind, Row};
use crm_views::{Effects, Source};
use serde_json::{Map, Value};

use crate::config::Config;
use crate::copies::{branch_fields, listed};
use crate::definitions::MORPH_TAIL;
use crate::navigation;
use crate::norm::{EntityKey, RootKey, State};
use crate::viewstate::{is_row_root, is_row_type, STORED_KINDS};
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

fn field_of(branch: &EntityKey) -> EntityKey {
    EntityKey {
        type_name: "Field".into(),
        id: branch.id.clone(),
    }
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
    pub fn is_empty(&self) -> bool {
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
    /// The state after an edit, its revision one higher; an edit of nothing gives the state as it is. An error: a put entity that lacks what
    /// the others of its type have, and an edit that brings a [flaw](crate::copies::Flaw) the state did not have.
    pub fn edited(
        &self,
        config: &Config,
        edit: &StateEdit,
        source: &mut dyn Source,
    ) -> Result<State, StateError> {
        if edit.is_empty() {
            return Ok(self.clone());
        }
        edit.check()?;
        self.has_every_key(edit)?;
        let mut next = self.clone();
        for key in &edit.remove_entities {
            self.is_no_branch(edit, key)?;
            if next.entities.remove(key).is_none() {
                return Err(wrong(format!("{} is not stored", named(key))));
            }
            if key.type_name == MORPH_TAIL {
                next.entities.remove(&field_of(key));
            }
            if key.type_name == FIELD_GROUP {
                for groups in next.views.field_group_order.values_mut() {
                    groups.retain(|id| *id != key.id);
                }
            }
        }
        for (key, doc) in &edit.put_entities {
            self.is_no_branch(edit, key)?;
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
        let is_definition =
            |key: &EntityKey| key.type_name == "Field" || key.type_name == MORPH_TAIL;
        if edit.put_entities.iter().any(|(key, _)| is_definition(key)) {
            let fields = branch_fields(&next).into_iter();
            next.entities.extend(fields.map(|(id, field)| {
                let type_name = "Field".into();
                (EntityKey { type_name, id }, field)
            }));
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
        next.revision = self.revision + 1;
        let mut flaws = next.flaws(config);
        if !flaws.is_empty() {
            let before = self.flaws(config);
            flaws.retain(|flaw| !before.contains(flaw));
        }
        match flaws.first() {
            Some(flaw) => Err(wrong(flaw.to_string())),
            None => Ok(next),
        }
    }

    /// The `Field` of a branch follows its head: nobody puts or removes it.
    fn is_no_branch(&self, edit: &StateEdit, key: &EntityKey) -> Result<(), StateError> {
        let tail = EntityKey {
            type_name: MORPH_TAIL.into(),
            id: key.id.clone(),
        };
        let is_branch = key.type_name == "Field"
            && (self.entities.contains_key(&tail)
                || edit.put_entities.iter().any(|(put, _)| *put == tail));
        if is_branch {
            return Err(wrong(format!("{} is kept as its head is", named(key))));
        }
        Ok(())
    }

    /// A list is refused as not imported as soon as one entity in it lacks an asked key.
    fn has_every_key(&self, edit: &StateEdit) -> Result<(), StateError> {
        let mut shared: BTreeMap<&str, Option<BTreeSet<&str>>> = BTreeMap::new();
        for (key, _) in &edit.put_entities {
            shared.entry(&key.type_name).or_default();
        }
        let fields: BTreeSet<&str> = self
            .entities
            .iter()
            .filter(|(key, _)| key.type_name == "Object")
            .flat_map(|(_, object)| listed(object.get("fieldsList"), "Field"))
            .collect();
        for (key, doc) in &self.entities {
            let Some(shared) = shared.get_mut(key.type_name.as_str()) else {
                continue;
            };
            if key.type_name == "Field" && !fields.contains(key.id.as_str()) {
                continue;
            }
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
}
