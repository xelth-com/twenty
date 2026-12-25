//! The navigation menu items of the stored state (WP-075): rows like those of the views, written through the rule of
//! `crm_views::navigation`.
//!
//! What the list shows depends on who asks (the items of the workspace and the reader's own), and `targetRecordIdentifier` on the
//! records and on what the reader may read of them. The first is decided here, for a [`Viewer`]; the second is not in this crate: the
//! gateway reads it and hands it to the reader ([`crate::reader::Reader::shown_to`]).

use std::collections::{BTreeMap, BTreeSet};

use crm_views::navigation::{self as rule, Stored};
use crm_views::rows::{Kind, NavigationMenuItemRow, Row};
use crm_views::{Caller, Context, Effects, Mutation, Outcome, Rules, Source};
use serde_json::{json, Map, Value};

use crate::norm::{EntityKey, RootKey, State};
use crate::viewstate::{Held, StoredState, Written};
use crate::{Refusal, StateError};

pub const LIST: &str = "navigationMenuItems";
pub const ONE: &str = "navigationMenuItem";
pub const TYPE: &str = "NavigationMenuItem";
/// The one field of an item that is not in its row.
pub const IDENTIFIER: &str = "targetRecordIdentifier";

/// Who a list of items is read for.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Viewer {
    #[default]
    Unknown,
    /// An API key: the items of the workspace.
    Key,
    /// A user workspace: the items of the workspace and its own.
    User(String),
}

pub fn is_root(field: &str) -> bool {
    field == LIST || field == ONE
}

/// The key the whole list is stored under: an empty list, there when the items were imported.
fn list_key() -> RootKey {
    RootKey {
        field: LIST.into(),
        args: "{}".into(),
    }
}

/// A stored state of format 4, which held the items as entities, with its items as rows, as an import of today makes them. Nothing
/// else of it is touched.
pub fn items_into_rows(stored: &mut StoredState) -> Result<(), StateError> {
    let (entities, others): (Vec<_>, _) = std::mem::take(&mut stored.entities)
        .into_iter()
        .partition(|(type_name, _, _)| type_name == TYPE);
    stored.entities = others;
    let (roots, others): (Vec<_>, _) = std::mem::take(&mut stored.roots)
        .into_iter()
        .partition(|(field, _, _)| is_root(field));
    stored.roots = others;
    let mut state = State::from_rows(entities, roots)?;
    state.views.custom_application_id = stored.control.custom_application_id.clone();
    state.views.next_ord = stored.control.next_ord;
    let items = state.take_navigation()?;
    state.put_navigation(items)?;
    let made = state.to_stored();
    stored.roots.extend(made.roots);
    stored.view_rows.extend(made.view_rows);
    stored.control.next_ord = made.control.next_ord;
    Ok(())
}

/// The object and the record an item names, when it names both.
pub fn target(item: &NavigationMenuItemRow) -> Option<(&str, &str)> {
    Some((
        item.target_object_metadata_id.as_deref()?,
        item.target_record_id.as_deref()?,
    ))
}

impl State {
    /// Every item, of every owner, in the order they were made in.
    pub fn navigation_items(&self) -> impl Iterator<Item = &NavigationMenuItemRow> {
        self.views
            .of_kind(Kind::NavigationMenuItem)
            .into_iter()
            .filter_map(|held| match &held.row {
                Row::NavigationMenuItem(item) => Some(item),
                _ => None,
            })
    }

    pub fn navigation_item(&self, id: &str) -> Option<&NavigationMenuItemRow> {
        match &self.views.get(Kind::NavigationMenuItem, id)?.row {
            Row::NavigationMenuItem(item) => Some(item),
            _ => None,
        }
    }

    /// Whether the workspace made the item: not an application.
    pub(crate) fn is_own(&self, item: &NavigationMenuItemRow) -> bool {
        item.application_id.is_some() && item.application_id == self.views.custom_application_id
    }

    pub(crate) fn items_of_view<'s>(
        &'s self,
        view: &'s str,
    ) -> impl Iterator<Item = (Kind, String)> + 's {
        self.navigation_items()
            .filter(move |item| item.view_id.as_deref() == Some(view))
            .map(|item| (Kind::NavigationMenuItem, item.id.clone()))
    }

    /// The items a viewer's list shows, in its order.
    pub fn navigation_shown(
        &self,
        viewer: &Viewer,
    ) -> Result<Vec<&NavigationMenuItemRow>, Refusal> {
        let own = |owner: &str| match viewer {
            Viewer::User(id) => Ok(id == owner),
            Viewer::Key => Ok(false),
            Viewer::Unknown => Err(Refusal::new(
                "caller",
                "a user has navigation menu items of its own, and nobody is known to be asking",
            )),
        };
        let mut shown = Vec::new();
        for item in self.navigation_items() {
            if match &item.user_workspace_id {
                None => true,
                Some(owner) => own(owner)?,
            } {
                shown.push(item);
            }
        }
        shown.sort_by(|a, b| a.position.total_cmp(&b.position));
        Ok(shown)
    }

    pub(crate) fn navigation_top(
        &self,
        field: &str,
        args: &Map<String, Value>,
        viewer: &Viewer,
    ) -> Result<Value, Refusal> {
        let refer = |item: &NavigationMenuItemRow| json!({"$ref": TYPE, "id": item.id});
        if field == LIST && args.is_empty() && self.roots.contains_key(&list_key()) {
            return Ok(self
                .navigation_shown(viewer)?
                .into_iter()
                .map(refer)
                .collect());
        }
        let one = (field == ONE && args.len() == 1)
            .then(|| args.get("id")?.as_str())
            .flatten()
            .and_then(|id| self.navigation_item(id));
        one.map(refer).ok_or_else(|| {
            Refusal::new(
                "argument-form",
                format!(
                    "{field}({}) was not imported and no rule derives it",
                    crate::canonical(&Value::Object(args.clone()))
                ),
            )
        })
    }

    /// The document of an item: `targetRecordIdentifier` only where it is null whoever asks.
    pub(crate) fn navigation_doc(&self, id: &str) -> Option<Map<String, Value>> {
        let held = self.views.get(Kind::NavigationMenuItem, id)?;
        let Row::NavigationMenuItem(item) = &held.row else {
            return None;
        };
        let Value::Object(mut doc) = item.answer() else {
            return None;
        };
        for key in &held.absent {
            doc.remove(key);
        }
        if target(item).is_none() {
            doc.insert(IDENTIFIER.into(), Value::Null);
        }
        Some(doc)
    }

    /// What the rule sees of the workspace.
    fn navigation_stored(&self, context: &Context) -> Stored {
        let ids = |type_name: &str| -> BTreeSet<String> {
            self.entities
                .keys()
                .filter(|k| k.type_name == type_name)
                .map(|k| k.id.clone())
                .collect()
        };
        Stored {
            items: self
                .navigation_items()
                .map(|item| NavigationMenuItemRow {
                    // the reads that an import takes do not give it
                    workspace_id: Some(context.workspace_id.clone()),
                    ..item.clone()
                })
                .collect(),
            objects: ids("Object"),
            views: self
                .views
                .of_kind(Kind::View)
                .iter()
                .map(|held| held.row.id().to_owned())
                .collect(),
            page_layouts: self
                .entities
                .iter()
                .filter(|(k, _)| k.type_name == "PageLayout")
                .filter_map(|(k, doc)| Some((k.id.clone(), doc.get("type")?.as_str()?.to_owned())))
                .collect(),
            channels: None,
            workflows: None,
            agents: None,
        }
    }

    /// One write end to end, as [`State::write`] is for the views.
    pub fn write_navigation(
        &self,
        rules: &Rules,
        caller: &Caller,
        context: &Context,
        mutation: Mutation<'_>,
        source: &mut dyn Source,
    ) -> Result<Written, StateError> {
        if !self.roots.contains_key(&list_key()) {
            return Err(StateError::Stored(
                "the navigation menu items were not imported".into(),
            ));
        }
        let stored = self.navigation_stored(context);
        match rule::apply(rules, caller, context, &stored, mutation, source) {
            Outcome::Effects(effects) => Ok(Written::Applied {
                state: Box::new(self.after_navigation(rules, &effects)?),
                effects,
            }),
            Outcome::Refusal(r) => Ok(Written::Refused(r)),
            Outcome::Unsupported(u) => Ok(Written::Unsupported(u)),
        }
    }

    fn after_navigation(&self, rules: &Rules, effects: &Effects) -> Result<State, StateError> {
        let mut before = self.clone();
        for (collection, _) in &effects.hash_moves {
            before.list_collection(collection, &rules.str_list("collections"));
        }
        before.apply_effects(effects)
    }

    /// The state without the items that point at deleted records.
    pub fn without_items_of(
        &self,
        context: &Context,
        records: &BTreeSet<String>,
        source: &mut dyn Source,
    ) -> Result<(State, Effects), StateError> {
        let rules = rule::rules();
        let stored = self.navigation_stored(context);
        match rule::records_deleted(rules, context, &stored, records, source) {
            Outcome::Effects(effects) => Ok((self.after_navigation(rules, &effects)?, effects)),
            _ => Err(StateError::Stored("the menu could not be changed".into())),
        }
    }

    /// A collection is listed from its first token on, at its place in the order of the reference.
    pub(crate) fn list_collection(&mut self, collection: &str, order: &[String]) {
        if self.hashes.iter().any(|(c, _)| c == collection) {
            return;
        }
        let place = |name: &str| order.iter().position(|o| o == name);
        let at = self
            .hashes
            .iter()
            .position(|(c, _)| place(c) > place(collection))
            .unwrap_or(self.hashes.len());
        self.hashes
            .insert(at, (collection.to_owned(), String::new()));
    }

    /// Takes the entities of the items out of an import, in the order the list gave them.
    pub(crate) fn take_navigation(&mut self) -> Result<Vec<Held>, StateError> {
        let mut docs: BTreeMap<String, Map<String, Value>> = BTreeMap::new();
        let keys: Vec<EntityKey> = self
            .entities
            .keys()
            .filter(|k| k.type_name == TYPE)
            .cloned()
            .collect();
        for key in keys {
            if let Some(doc) = self.entities.remove(&key) {
                docs.insert(key.id, doc);
            }
        }
        let listed = self.roots.remove(&list_key());
        self.roots.retain(|k, _| !is_root(&k.field));
        let Some(Value::Array(listed)) = listed else {
            if docs.is_empty() {
                return Ok(Vec::new());
            }
            return Err(StateError::Ingest(
                "navigation menu items were met and their list was not".into(),
            ));
        };
        self.roots.insert(list_key(), json!([]));
        let mut held = Vec::new();
        for reference in &listed {
            let id = reference
                .get("id")
                .and_then(Value::as_str)
                .unwrap_or_default();
            let Some(mut doc) = docs.remove(id) else {
                return Err(StateError::Ingest(format!(
                    "the navigation menu item {id} is listed and was not selected with its fields"
                )));
            };
            if let Some((key, _)) = doc.iter().find(|(_, v)| v.get("$variants").is_some()) {
                return Err(StateError::Ingest(format!(
                    "navigation menu item {id}: {key} differs by where it was seen"
                )));
            }
            for (name, other) in [
                ("folderId", "parentId"),
                ("inboxChannelId", "agentChatChannelId"),
            ] {
                if let Some(value) = doc.remove(name) {
                    doc.entry(other).or_insert(value);
                }
            }
            doc.remove(IDENTIFIER);
            let absent = crate::viewstate::flat_keys(Kind::NavigationMenuItem)
                .into_iter()
                .filter(|k| !doc.contains_key(k))
                .collect();
            let row = Row::from_value(Kind::NavigationMenuItem, Value::Object(doc))
                .map_err(|e| StateError::Ingest(format!("navigation menu item {id}: {e}")))?;
            held.push(Held {
                ord: 0,
                row,
                absent,
            });
        }
        if let Some(id) = docs.keys().next() {
            return Err(StateError::Ingest(format!(
                "the navigation menu item {id} is in no list"
            )));
        }
        Ok(held)
    }

    /// Puts them back as rows in their stored form, once the workspace's own application is known.
    pub(crate) fn put_navigation(&mut self, items: Vec<Held>) -> Result<(), StateError> {
        for mut held in items {
            let Row::NavigationMenuItem(item) = held.row else {
                continue;
            };
            let application = self.views.custom_application_id.clone();
            let item = rule::stored_form(
                rule::rules(),
                application.as_deref().unwrap_or_default(),
                item,
            );
            if application.is_none() && item.overrides.is_some() {
                return Err(StateError::Ingest(format!(
                    "the workspace changed the navigation menu item {}, and its own application is not known",
                    item.id
                )));
            }
            held.ord = self.views.next_ord;
            self.views.next_ord += 1;
            held.row = Row::NavigationMenuItem(item);
            self.views
                .rows
                .insert((Kind::NavigationMenuItem, held.row.id().to_owned()), held);
        }
        Ok(())
    }
}
