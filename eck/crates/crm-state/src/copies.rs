//! What a state says more than once, and whether it says the same everywhere (WP-087, 3.2, check 6). A definition is an entity and also an
//! entry of its parent's list, a root under its id, a part of a page, a line of its application's content; what forgets one of them
//! leaves an answer that is wrong or refused. [`State::flaws`] finds them all, [`State::edited`] refuses an edit that brings one.
//!
//! The recorded state of v2.74.0 has none but roots that were not recorded (`tests/it/copies.rs`). Not looked at, each for a reason:
//! * the configuration and the object of a widget: a chart stays and names a field that is gone (observation 45);
//! * `content.views`, `viewFields` and `navigationMenuItems` of an application: a view write leaves them as imported (WP-064);
//! * `content.roles`, which lists roles `getRoles` does not, and the `count` of a line, which counts records;
//! * `MinimalObjectMetadata.color`, null where the object has a text; the `universalIdentifier` of a command menu item in the content,
//!   null in the item itself.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use crm_views::rows::Kind;
use serde_json::{json, Map, Value};

use crate::config::Config;
use crate::definitions::MORPH_TAIL;
use crate::navigation;
use crate::norm::{EntityKey, RootKey, State};
use crate::viewstate::{is_row_root, kind_of, type_of};

/// One place where a state does not agree with itself.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Flaw {
    pub entity: String,
    pub place: String,
    pub why: String,
}

impl fmt::Display for Flaw {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} in {}: {}", self.entity, self.place, self.why)
    }
}

/// Said of an entity whose root under its id is not there, though others of its type have theirs.
pub const NO_ROOT: &str = "the root is not there";

/// (type, type of the parent, the parent's list, the key that names the parent).
const LISTS: [(&str, &str, &str, Option<&str>); 9] = [
    ("Field", "Object", "fieldsList", Some("objectMetadataId")),
    ("Index", "Object", "indexMetadataList", None),
    ("IndexField", "Index", "indexFieldMetadataList", None),
    ("SearchField", "Object", "searchFieldMetadataList", None),
    ("PageLayoutTab", "PageLayout", "tabs", Some("pageLayoutId")),
    (
        "PageLayoutWidget",
        "PageLayoutTab",
        "widgets",
        Some("pageLayoutTabId"),
    ),
    (
        "FieldPermission",
        "Role",
        "fieldPermissions",
        Some("roleId"),
    ),
    (
        "RolePermissionFlag",
        "Role",
        "permissionFlags",
        Some("roleId"),
    ),
    ("ApplicationContentItem", "Application", "content", None),
];

/// (type, root, its arguments, where in it the list is).
const ROOT_LISTS: [(&str, &str, &str, &str); 8] = [
    (
        "Object",
        "objects",
        r#"{"paging":{"first":1000}}"#,
        "/edges",
    ),
    (
        "MinimalObjectMetadata",
        "minimalMetadata",
        "{}",
        "/objectMetadataItems",
    ),
    ("PageLayout", "getPageLayouts", "{}", ""),
    ("CommandMenuItem", "commandMenuItems", "{}", ""),
    ("Role", "getRoles", "{}", ""),
    ("Application", "findManyApplications", "{}", ""),
    ("PermissionFlag", "getPermissionFlags", "{}", ""),
    ("TimelineActivityType", "timelineActivityTypes", "{}", ""),
];

/// (list of an application's content, type, the key its label is made from).
const CONTENT: [(&str, &str, &str); 5] = [
    ("objects", "Object", "labelPlural"),
    ("fields", "Field", "label"),
    ("commandMenuItems", "CommandMenuItem", "label"),
    ("pageLayouts", "PageLayout", "name"),
    ("pageLayoutTabs", "PageLayoutTab", "title"),
];

/// The page the reference answers a connection asked without arguments with.
const PAGE: usize = 10;

/// The first page of a connection over `ids`, as the reference answers it: by id descending.
pub fn first_page<'a>(type_name: &str, ids: impl IntoIterator<Item = &'a str>) -> Value {
    let mut ids: Vec<&str> = ids.into_iter().collect();
    ids.sort_unstable_by(|a, b| b.cmp(a));
    let cursor = |id: &&str| STANDARD.encode(json!({ "id": id }).to_string());
    let page = &ids[..ids.len().min(PAGE)];
    let edges: Vec<Value> = page
        .iter()
        .map(|id| json!({ "node": refer(type_name, id), "cursor": cursor(id) }))
        .collect();
    json!({
        "pageInfo": {
            "hasNextPage": ids.len() > PAGE,
            "hasPreviousPage": false,
            "startCursor": page.first().map(cursor),
            "endCursor": page.last().map(cursor),
        },
        "edges": edges,
    })
}

fn refer(type_name: &str, id: &str) -> Value {
    json!({ "$ref": type_name, "id": id })
}

/// Every reference in a value, as (type, id).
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

/// The ids of the entities of a type a list names. A list the import saw in two forms names what either does, once.
pub(crate) fn listed<'a>(list: Option<&'a Value>, type_name: &str) -> Vec<&'a str> {
    let mut refs = Vec::new();
    if let Some(list) = list {
        refs_in(list, &mut refs);
    }
    let mut ids: Vec<&str> = refs
        .into_iter()
        .filter(|(found, _)| *found == type_name)
        .map(|(_, id)| id)
        .collect();
    if list.is_some_and(|list| list.get("$variants").is_some()) {
        ids.sort_unstable();
        ids.dedup();
    }
    ids
}

/// The type a key names an entity of by its plain id.
fn named_by(key: &str) -> Option<&'static str> {
    if key.ends_with("ieldMetadataId") {
        return Some("Field");
    }
    Some(match key {
        "objectMetadataId"
        | "targetObjectMetadataId"
        | "navigationTargetObjectMetadataId"
        | "availabilityObjectMetadataId" => "Object",
        "viewId" => "View",
        "viewFieldGroupId" => "ViewFieldGroup",
        "viewFilterGroupId" | "parentViewFilterGroupId" => "ViewFilterGroup",
        "pageLayoutId" => "PageLayout",
        "pageLayoutTabId" | "defaultTabToFocusOnMobileAndSidePanelId" => "PageLayoutTab",
        "roleId" => "Role",
        "applicationId" => "Application",
        "frontComponentId" => "FrontComponent",
        _ => return None,
    })
}

/// Texts of a copy: an empty one and none are the same.
fn same_text(a: Option<&Value>, b: Option<&Value>) -> bool {
    let text = |value: Option<&Value>| {
        value
            .and_then(Value::as_str)
            .filter(|text| !text.is_empty())
            .map(str::to_owned)
    };
    text(a) == text(b)
}

struct Check<'s> {
    state: &'s State,
    /// The branches of morph relations, whose `Field` entities are no fields.
    tails: BTreeSet<&'s str>,
    flaws: BTreeSet<Flaw>,
}

impl State {
    /// Every place where the state does not agree with itself.
    pub fn flaws(&self, config: &Config) -> BTreeSet<Flaw> {
        let mut check = Check {
            state: self,
            tails: BTreeSet::new(),
            flaws: BTreeSet::new(),
        };
        check.references();
        check.branches();
        check.lists();
        check.roots_by_id(config);
        check.minimal_objects();
        check.pages();
        check.applications();
        check.plain_ids();
        check.flaws
    }

    fn holds(&self, type_name: &str, id: &str) -> bool {
        match kind_of(type_name) {
            Some(kind) => self.views.get(kind, id).is_some(),
            None if type_name == "MinimalView" => self.views.get(Kind::View, id).is_some(),
            None => self.entity(type_name, id).is_some(),
        }
    }

    fn of_type<'s>(
        &'s self,
        type_name: &'s str,
    ) -> impl Iterator<Item = (&'s str, &'s Map<String, Value>)> {
        let from = EntityKey {
            type_name: type_name.to_owned(),
            id: String::new(),
        };
        self.entities
            .range(from..)
            .take_while(move |(key, _)| key.type_name == type_name)
            .map(|(key, doc)| (key.id.as_str(), doc))
    }

    fn plain_root(&self, field: &str, args: &str) -> Option<&Value> {
        self.roots.get(&RootKey {
            field: field.to_owned(),
            args: args.to_owned(),
        })
    }
}

impl<'s> Check<'s> {
    fn flaw(&mut self, type_name: &str, id: &str, place: impl Into<String>, why: &str) {
        self.flaws.insert(Flaw {
            entity: format!("{type_name} {id}"),
            place: place.into(),
            why: why.to_owned(),
        });
    }

    fn references(&mut self) {
        let state = self.state;
        let mut refs = Vec::new();
        for (key, doc) in &state.entities {
            for (field, value) in doc {
                refs_in(value, &mut refs);
                for (type_name, id) in refs.drain(..) {
                    if !state.holds(type_name, id) {
                        let place = format!("{} {}.{field}", key.type_name, key.id);
                        self.flaw(type_name, id, place, "it is not stored");
                    }
                }
            }
        }
        for (key, value) in &state.roots {
            refs_in(value, &mut refs);
            for (type_name, id) in refs.drain(..) {
                if !state.holds(type_name, id) {
                    let place = format!("{}({})", key.field, key.args);
                    self.flaw(type_name, id, place, "it is not stored");
                }
            }
        }
    }

    /// The branches of a head, and the `Field` of id and name each is referred to by.
    fn branches(&mut self) {
        let state = self.state;
        let mut named = BTreeSet::new();
        for (head, doc) in state.of_type("Field") {
            let entries = doc.get("morphRelations").and_then(Value::as_array);
            for entry in entries.into_iter().flatten() {
                let source = entry.pointer("/sourceFieldMetadata/id");
                let Some(id) = source.and_then(Value::as_str) else {
                    continue;
                };
                let place = format!("Field {head}.morphRelations");
                if !named.insert(id) {
                    self.flaw(MORPH_TAIL, id, place, "it is a branch of two");
                } else if state.entity(MORPH_TAIL, id).is_none() {
                    self.flaw(MORPH_TAIL, id, place, "it is not stored");
                }
            }
        }
        let fields = branch_fields(state);
        for (id, _) in state.of_type(MORPH_TAIL) {
            if !named.contains(id) {
                self.flaw(MORPH_TAIL, id, "Field.morphRelations", "no head names it");
            }
            if state.entity("Field", id) != fields.get(id) {
                let why = "it is not the id of the branch and the name of its head";
                self.flaw("Field", id, format!("{MORPH_TAIL} {id}"), why);
            }
            self.tails.insert(id);
        }
    }

    fn lists(&mut self) {
        let state = self.state;
        for (child, parent, key, back) in LISTS {
            let mut seen = BTreeSet::new();
            for (id, doc) in state.of_type(parent) {
                for one in listed(doc.get(key), child) {
                    let place = format!("{parent} {id}.{key}");
                    let named = back
                        .and_then(|back| state.entity(child, one)?.get(back))
                        .and_then(Value::as_str);
                    if named.is_some_and(|named| named != id) {
                        self.flaw(child, one, place, "it names another parent");
                    } else if !seen.insert(one) {
                        self.flaw(child, one, place, "it is listed twice");
                    }
                }
            }
            self.unlisted(child, &seen, &format!("{parent}.{key}"));
        }
        for (child, field, args, at) in ROOT_LISTS {
            let list = state
                .plain_root(field, args)
                .and_then(|root| root.pointer(at));
            let mut seen = BTreeSet::new();
            for one in listed(list, child) {
                if !seen.insert(one) {
                    self.flaw(child, one, format!("{field}({args})"), "it is listed twice");
                }
            }
            self.unlisted(child, &seen, &format!("{field}({args})"));
        }
    }

    fn unlisted(&mut self, type_name: &str, seen: &BTreeSet<&str>, place: &str) {
        let state = self.state;
        for (id, _) in state.of_type(type_name) {
            let is_branch = type_name == "Field" && self.tails.contains(id);
            if !is_branch && !seen.contains(id) {
                self.flaw(type_name, id, place, "it is not listed");
            }
        }
    }

    /// The roots asked by an id: there for every entity of the type or for none, and what the entity says.
    fn roots_by_id(&mut self, config: &Config) {
        let state = self.state;
        for source in &config.ids {
            if is_row_root(&source.field) || navigation::is_root(&source.field) {
                continue;
            }
            let from = RootKey {
                field: source.field.clone(),
                args: String::new(),
            };
            let mut asked = BTreeSet::new();
            let roots = state.roots.range(from..);
            for (key, value) in roots.take_while(|(key, _)| key.field == source.field) {
                let args: Value = serde_json::from_str(&key.args).unwrap_or(Value::Null);
                let Some(id) = args.get(&source.arg).and_then(Value::as_str) else {
                    continue;
                };
                asked.insert(id.to_owned());
                let place = format!("{}({})", key.field, key.args);
                if !state.holds(&source.entity, id) {
                    self.flaw(&source.entity, id, place, "it is not stored");
                } else if self
                    .answer_by_id(&source.field, &source.arg, &source.entity, id)
                    .is_some_and(|said| said != *value)
                {
                    self.flaw(&source.entity, id, place, "the root says something else");
                }
            }
            if asked.is_empty() {
                continue;
            }
            let ids: Vec<&str> = match kind_of(&source.entity) {
                Some(kind) => {
                    let rows = state.views.rows.keys();
                    rows.filter(|(of, _)| *of == kind)
                        .map(|(_, id)| id.as_str())
                        .collect()
                }
                None => state.of_type(&source.entity).map(|(id, _)| id).collect(),
            };
            for id in ids.into_iter().filter(|id| !asked.contains(*id)) {
                self.flaw(&source.entity, id, source.field.as_str(), NO_ROOT);
            }
        }
    }

    /// `None`: nothing else in the state says what the root answers.
    fn answer_by_id(&self, field: &str, arg: &str, type_name: &str, id: &str) -> Option<Value> {
        let list = |key: &str| self.state.entity(type_name, id)?.get(key).cloned();
        let said = match field {
            "getPageLayoutTabs" => list("tabs"),
            "getPageLayoutWidgets" => list("widgets").map(|widgets| self.as_created(widgets)),
            "getViewFieldGroups" => {
                let groups = self.state.views.field_group_order.get(id);
                let groups = groups.into_iter().flatten();
                Some(
                    groups
                        .map(|id| refer(type_of(Kind::ViewFieldGroup), id))
                        .collect(),
                )
            }
            _ => (arg == "id").then(|| refer(type_name, id)),
        };
        said.filter(|said| said.get("$variants").is_none())
    }

    /// The root has the widgets of a tab in the order they were made in, the tab in one of its own.
    fn as_created(&self, widgets: Value) -> Value {
        let Value::Array(mut widgets) = widgets else {
            return widgets;
        };
        widgets.sort_by_cached_key(|widget| {
            let id = widget.get("id").and_then(Value::as_str).unwrap_or_default();
            let made = self.state.entity("PageLayoutWidget", id);
            let made = made.and_then(|made| made.get("createdAt")?.as_str());
            (made.map(str::to_owned), id.to_owned())
        });
        Value::Array(widgets)
    }

    fn minimal_objects(&mut self) {
        const MINIMAL: &str = "MinimalObjectMetadata";
        let state = self.state;
        for (id, object) in state.of_type("Object") {
            let Some(minimal) = state.entity(MINIMAL, id) else {
                self.flaw("Object", id, MINIMAL, "it is not there");
                continue;
            };
            for (key, value) in minimal {
                if key != "color" && object.get(key) != Some(value) {
                    let place = format!("{MINIMAL} {id}.{key}");
                    self.flaw("Object", id, place, "the copy says something else");
                }
            }
        }
        for (id, _) in state.of_type(MINIMAL) {
            if state.entity("Object", id).is_none() {
                self.flaw(MINIMAL, id, "Object", "it is the copy of none");
            }
        }
    }

    /// The connections asked without arguments. A field on the page of all of them also carries its object, which no other listing asks.
    fn pages(&mut self) {
        const WHY: &str = "the page is not the first ten by id";
        let state = self.state;
        let mut fields: Vec<&str> = Vec::new();
        for (id, object) in state.of_type("Object") {
            let of_object = listed(object.get("fieldsList"), "Field");
            let indexes = listed(object.get("indexMetadataList"), "Index");
            for (key, type_name, ids) in [
                ("fields", "Field", &of_object),
                ("indexMetadatas", "Index", &indexes),
            ] {
                let page = first_page(type_name, ids.iter().copied());
                if object.get(key).is_some_and(|held| *held != page) {
                    self.flaw("Object", id, format!("Object {id}.{key}"), WHY);
                }
            }
            fields.extend(of_object);
        }
        let objects: Vec<&str> = state.of_type("Object").map(|(id, _)| id).collect();
        for (field, type_name, ids) in [("fields", "Field", fields), ("objects", "Object", objects)]
        {
            let Some(held) = state.plain_root(field, "{}") else {
                continue;
            };
            if *held != first_page(type_name, ids) {
                self.flaw(type_name, "of the workspace", format!("{field}({{}})"), WHY);
            }
        }
        for id in listed(state.plain_root("fields", "{}"), "Field") {
            let Some(field) = state.entity("Field", id) else {
                continue;
            };
            let object = field.get("objectMetadataId").and_then(Value::as_str);
            if field.get("object") != object.map(|id| refer("Object", id)).as_ref() {
                let why = "it is on the page and does not say its object";
                self.flaw("Field", id, format!("Field {id}.object"), why);
            }
        }
    }

    fn applications(&mut self) {
        let state = self.state;
        for (application, doc) in state.of_type("Application") {
            for (key, type_name) in [
                ("objects", "Object"),
                ("commandMenuItems", "CommandMenuItem"),
            ] {
                let Some(list) = doc.get(key) else { continue };
                let named: BTreeSet<&str> = listed(Some(list), type_name).into_iter().collect();
                let own: BTreeSet<&str> = state
                    .of_type(type_name)
                    .filter(|(_, one)| {
                        one.get("applicationId").and_then(Value::as_str) == Some(application)
                    })
                    .map(|(id, _)| id)
                    .collect();
                for id in named.symmetric_difference(&own) {
                    let place = format!("Application {application}.{key}");
                    let why = "the list is not that of the application's own";
                    self.flaw(type_name, id, place, why);
                }
            }
            for (list, type_name, label) in CONTENT {
                let lines = doc.get("content").and_then(|content| content.get(list));
                for id in listed(lines, "ApplicationContentItem") {
                    let place = format!("Application {application}.content.{list}");
                    self.line_of_content(id, type_name, label, place);
                }
            }
        }
    }

    fn line_of_content(&mut self, id: &str, type_name: &str, label: &str, place: String) {
        let state = self.state;
        let Some(line) = state.entity("ApplicationContentItem", id) else {
            return;
        };
        let Some(entity) = state.entity(type_name, id) else {
            self.flaw(type_name, id, place, "it is not stored");
            return;
        };
        // a branch is listed as a field, and its texts are not in the state
        if type_name == "Field" && self.tails.contains(id) {
            return;
        }
        for (key, of) in [
            ("label", label),
            ("icon", "icon"),
            ("color", "color"),
            ("description", "description"),
            ("universalIdentifier", "universalIdentifier"),
        ] {
            let unnamed = type_name == "CommandMenuItem" && key == "universalIdentifier";
            if entity.contains_key(of) && !unnamed && !same_text(line.get(key), entity.get(of)) {
                let place = format!("{place}, `{key}`");
                self.flaw(type_name, id, place, "the line says something else");
            }
        }
    }

    fn plain_ids(&mut self) {
        let state = self.state;
        for (key, doc) in &state.entities {
            let owner = (key.type_name.as_str(), key.id.as_str());
            if owner.0 == "PageLayoutWidget" {
                self.plain_id(owner, "pageLayoutTabId", doc.get("pageLayoutTabId"));
                continue;
            }
            for (field, value) in doc {
                self.plain_id(owner, field, Some(value));
            }
            if owner.0 == "Role" {
                let mut objects = Vec::new();
                values_of(
                    "objectMetadataId",
                    doc.get("objectPermissions"),
                    &mut objects,
                );
                for id in objects.into_iter().filter(|id| !state.holds("Object", id)) {
                    let place = format!("Role {}.objectPermissions", owner.1);
                    self.flaw("Object", id, place, "it is not stored");
                }
            }
        }
        for ((kind, id), held) in &state.views.rows {
            let Value::Object(row) = held.row.to_value() else {
                continue;
            };
            let owner = (type_of(*kind), id.as_str());
            for (field, value) in &row {
                self.plain_id(owner, field, Some(value));
            }
            if *kind == Kind::NavigationMenuItem {
                let parent = row.get("parentId").and_then(Value::as_str);
                if let Some(parent) = parent.filter(|id| !state.holds(owner.0, id)) {
                    let place = format!("{} {id}.parentId", owner.0);
                    self.flaw(owner.0, parent, place, "it is not stored");
                }
            }
        }
    }

    fn plain_id(&mut self, owner: (&str, &str), field: &str, value: Option<&Value>) {
        let Some((type_name, id)) = named_by(field).zip(value.and_then(Value::as_str)) else {
            return;
        };
        if !self.state.holds(type_name, id) {
            let place = format!("{} {}.{field}", owner.0, owner.1);
            self.flaw(type_name, id, place, "it is not stored");
        }
    }
}

/// The texts under a key, at any depth.
fn values_of<'a>(key: &str, value: Option<&'a Value>, out: &mut Vec<&'a str>) {
    match value {
        Some(Value::Array(all)) => all.iter().for_each(|one| values_of(key, Some(one), out)),
        Some(Value::Object(map)) => {
            out.extend(map.get(key).and_then(Value::as_str));
            map.values().for_each(|one| values_of(key, Some(one), out));
        }
        _ => {}
    }
}

/// The `Field` each branch is referred to by, by its id: it bears the name of its head (`target`, where the branch itself is
/// `targetPerson`). Nobody lists it: [`State::edited`] keeps it.
pub(crate) fn branch_fields(state: &State) -> BTreeMap<String, Map<String, Value>> {
    let mut fields = BTreeMap::new();
    for (_, head) in state.of_type("Field") {
        let Some(name) = head.get("name") else {
            continue;
        };
        let entries = head.get("morphRelations").and_then(Value::as_array);
        for entry in entries.into_iter().flatten() {
            let id = entry.pointer("/sourceFieldMetadata/id");
            let Some(id) = id.and_then(Value::as_str) else {
                continue;
            };
            if state.entity(MORPH_TAIL, id).is_some() {
                let field = [("id", Value::from(id)), ("name", name.clone())];
                let field = field.map(|(key, value)| (key.to_owned(), value));
                fields.insert(id.to_owned(), Map::from_iter(field));
            }
        }
    }
    fields
}
