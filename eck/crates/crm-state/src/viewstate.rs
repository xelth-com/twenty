//! Views held as **flat rows** (WP-064 decision 6: one stored truth).
//!
//! A view and each of its six kinds of children is one [`crm_views::Row`], kept once under (kind, id) with its place in the
//! physical order of the table it came from (`ord`) and the set of keys the import did *not* have (`absent`: a key that is
//! `None` in the row and absent is not the same as one that is `null`). `View`, `ViewField`, `ViewFilter`, `ViewFilterGroup`,
//! `ViewSort`, `ViewGroup` and `MinimalView` are no longer entities of the normalised copy: the reader builds each one's
//! document from its row ([`State::doc`]), the roots that list them are derived ([`State::top`]), and
//! `MinimalMetadata.collectionHashes` is a list of stored tokens a write replaces.
//!
//! What is read in which order (from the recordings, see `docs/notes/view-editing.md`, "Stage 2a"):
//! * the nested lists of a `View`, the whole-table roots (`getViewFilters`, ...) and `MinimalMetadata.views` are the
//!   order the rows were **made** in: `ord` (given when a row is created; no update moves it - one stored order for all six kinds);
//! * `getViews` is sorted by (position, id); `getViewFields(viewId)` by (position, id).

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};

use crm_views::rows::{Kind, Row, ViewFieldGroupRef};
use crm_views::{Effects, FieldMeta, Meta, ObjectMeta, Stored};
use serde_json::{json, Map, Value};

use crate::norm::{EntityKey, State};
use crate::StateError;

/// The format of the stored state. Format 1 (no number was stored) kept the six view types as entities and
/// `collectionHashes` inside the `minimalMetadata` root; it is not read any more. Format 2 held the view rows of v2.59.3 (`visibility`,
/// `deletedAt`); format 3 held those of v2.65.1, on a branch that was never deployed; format 4 holds those of v2.74.0 (`crm_views::rows`); format 5
/// holds the navigation menu items as rows too, before they were entities ([`crate::navigation`]); format 6 adds the branch fields of the
/// morph relations ([`crate::definitions::MORPH_TAIL`]). A store of another format is not read: it is imported again, one of format 4 or 5
/// is filled (`crm-import --fill-definitions`), one of format 2 migrated (`crm-migrate`).
pub const STATE_FORMAT: u32 = 6;

/// The fields of a `MinimalView`, each the view row's own.
const MINIMAL_VIEW: [&str; 10] = [
    "id",
    "universalIdentifier",
    "name",
    "icon",
    "type",
    "key",
    "objectMetadataId",
    "position",
    "isPrivate",
    "isActive",
];

/// The six kinds of rows, in the order the rows are listed.
pub const KINDS: [Kind; 6] = [
    Kind::View,
    Kind::ViewField,
    Kind::ViewFilter,
    Kind::ViewFilterGroup,
    Kind::ViewSort,
    Kind::ViewGroup,
];

/// Every kind of stored row: the six, and the navigation menu items, which belong to no view.
pub const STORED_KINDS: [Kind; 7] = [
    Kind::View,
    Kind::ViewField,
    Kind::ViewFilter,
    Kind::ViewFilterGroup,
    Kind::ViewSort,
    Kind::ViewGroup,
    Kind::NavigationMenuItem,
];

/// The GraphQL type of a kind of row.
pub fn type_of(kind: Kind) -> &'static str {
    match kind {
        Kind::View => "View",
        Kind::ViewField => "ViewField",
        Kind::ViewFilter => "ViewFilter",
        Kind::ViewFilterGroup => "ViewFilterGroup",
        Kind::ViewSort => "ViewSort",
        Kind::ViewGroup => "ViewGroup",
        Kind::ViewFieldGroup => "ViewFieldGroup",
        Kind::NavigationMenuItem => "NavigationMenuItem",
    }
}

/// The kind of row a GraphQL type is, if it is stored as rows.
pub fn kind_of(type_name: &str) -> Option<Kind> {
    STORED_KINDS.into_iter().find(|k| type_of(*k) == type_name)
}

/// The nested list of a view that holds the rows of a kind.
pub fn list_of(kind: Kind) -> &'static str {
    match kind {
        Kind::ViewField => "viewFields",
        Kind::ViewFilter => "viewFilters",
        Kind::ViewFilterGroup => "viewFilterGroups",
        Kind::ViewSort => "viewSorts",
        Kind::ViewGroup => "viewGroups",
        Kind::ViewFieldGroup => "viewFieldGroups",
        Kind::View => "views",
        Kind::NavigationMenuItem => "navigationMenuItems",
    }
}

/// A type the normalised copy does not keep: it is read from the rows.
pub fn is_row_type(type_name: &str) -> bool {
    kind_of(type_name).is_some() || type_name == "MinimalView"
}

/// The root fields whose answers are derived from the rows.
pub fn is_row_root(field: &str) -> bool {
    matches!(
        field,
        "getViews"
            | "getView"
            | "getViewFields"
            | "getViewField"
            | "getViewFilters"
            | "getViewFilter"
            | "getViewFilterGroups"
            | "getViewFilterGroup"
            | "getViewSorts"
            | "getViewSort"
            | "getViewGroups"
            | "getViewGroup"
    )
}

/// The smallest JSON that is a row of the kind: the required keys of the row type.
fn skeleton(kind: Kind) -> Value {
    match kind {
        Kind::View => {
            json!({"id": "", "name": "", "objectMetadataId": "", "type": "", "icon": "", "position": 0,
            "isCompact": false, "shouldHideEmptyGroups": false, "shouldDisplayGroupsAsTabs": false, "groupLoadLimit": 0, "isPrivate": false})
        }
        Kind::ViewField => {
            json!({"id": "", "viewId": "", "fieldMetadataId": "", "isVisible": false, "isCanonical": false, "position": 0, "size": 0})
        }
        Kind::ViewFilter => {
            json!({"id": "", "viewId": "", "fieldMetadataId": "", "operand": "", "value": null})
        }
        Kind::ViewFilterGroup => json!({"id": "", "viewId": "", "logicalOperator": ""}),
        Kind::ViewSort => json!({"id": "", "viewId": "", "fieldMetadataId": "", "direction": ""}),
        Kind::ViewGroup => {
            json!({"id": "", "viewId": "", "fieldValue": "", "isVisible": false, "position": 0})
        }
        Kind::ViewFieldGroup => json!({}),
        Kind::NavigationMenuItem => json!({"id": "", "type": "", "position": 0}),
    }
}

/// The keys of the flat row of a kind (30 for a view, 19 for a view field, ...), in the order of the row type.
pub fn flat_keys(kind: Kind) -> Vec<String> {
    match Row::from_value(kind, skeleton(kind)).map(|r| r.to_value()) {
        Ok(Value::Object(m)) => m.keys().cloned().collect(),
        _ => Vec::new(),
    }
}

/// One held row.
#[derive(Clone, Debug, PartialEq)]
pub struct Held {
    /// The place in the order the rows were made in (a counter of the state; a created row gets the next one, an update keeps it).
    pub ord: u64,
    pub row: Row,
    /// Keys of the flat row that no source of the import had: `row` has `None` there, and the answer must not say `null`.
    pub absent: BTreeSet<String>,
}

/// All the rows, and what is not in a row but is part of the views.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ViewState {
    pub rows: BTreeMap<(Kind, String), Held>,
    /// Per view, the view field groups in their physical order (the groups themselves stay entities).
    pub field_group_order: BTreeMap<String, Vec<String>>,
    /// The application of the workspace's own (custom) objects: `View.isCustom` is "made by it".
    pub custom_application_id: Option<String>,
    /// The next `ord`.
    pub next_ord: u64,
    /// The views that a write gave a name since the import: what the imported texts of a locale say of their name no longer holds.
    pub named: BTreeSet<String>,
}

impl ViewState {
    pub fn get(&self, kind: Kind, id: &str) -> Option<&Held> {
        self.rows.get(&(kind, id.to_string()))
    }

    /// The rows of a kind, in physical order.
    pub fn of_kind(&self, kind: Kind) -> Vec<&Held> {
        let mut v: Vec<&Held> = self
            .rows
            .iter()
            .filter(|((k, _), _)| *k == kind)
            .map(|(_, h)| h)
            .collect();
        v.sort_by_key(|h| h.ord);
        v
    }

    /// The rows of a kind that belong to a view, in physical order.
    pub fn children(&self, kind: Kind, view_id: &str) -> Vec<&Held> {
        let mut v: Vec<&Held> = self
            .rows
            .iter()
            .filter(|((k, _), h)| *k == kind && view_id_of(&h.row) == Some(view_id))
            .map(|(_, h)| h)
            .collect();
        v.sort_by_key(|h| h.ord);
        v
    }

    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }
}

/// The `viewId` of a child row.
pub fn view_id_of(row: &Row) -> Option<&str> {
    match row {
        Row::View(_) | Row::NavigationMenuItem(_) => None,
        Row::ViewField(r) => Some(&r.view_id),
        Row::ViewFilter(r) => Some(&r.view_id),
        Row::ViewFilterGroup(r) => Some(&r.view_id),
        Row::ViewSort(r) => Some(&r.view_id),
        Row::ViewGroup(r) => Some(&r.view_id),
    }
}

fn position_of(row: &Row) -> f64 {
    match row {
        Row::View(r) => r.position,
        Row::ViewField(r) => r.position,
        Row::ViewGroup(r) => r.position,
        _ => 0.0,
    }
}

fn ref_of(type_name: &str, id: &str) -> Value {
    json!({"$ref": type_name, "id": id})
}

fn refs(kind: Kind, held: &[&Held]) -> Value {
    Value::Array(
        held.iter()
            .map(|h| ref_of(type_of(kind), h.row.id()))
            .collect(),
    )
}

impl State {
    /// The document of a stored entity or of a row: the entity as stored, or the document built from the row. `None` where
    /// there is none. `View.isCustom`, `ViewField.isOverridden` and the nested lists are computed here, not stored.
    pub fn doc(&self, type_name: &str, id: &str) -> Option<Cow<'_, Map<String, Value>>> {
        if let Some(kind) = kind_of(type_name) {
            if kind == Kind::NavigationMenuItem {
                return self.navigation_doc(id).map(Cow::Owned);
            }
            return self.row_doc(kind, id).map(Cow::Owned);
        }
        if type_name == "MinimalView" {
            let mut m = self.row_doc(Kind::View, id)?;
            m.retain(|k, _| MINIMAL_VIEW.contains(&k.as_str()));
            return Some(Cow::Owned(m));
        }
        if type_name == "ViewFieldGroup" {
            let doc = self.entity(type_name, id)?;
            let mut m = doc.clone();
            let members: Vec<&Held> = self
                .views
                .of_kind(Kind::ViewField)
                .into_iter()
                .filter(|h| matches!(&h.row, Row::ViewField(f) if f.view_field_group_id.as_deref() == Some(id)))
                .collect();
            m.insert("viewFields".into(), refs(Kind::ViewField, &members));
            return Some(Cow::Owned(m));
        }
        self.entity(type_name, id).map(Cow::Borrowed)
    }

    fn row_doc(&self, kind: Kind, id: &str) -> Option<Map<String, Value>> {
        let h = self.views.get(kind, id)?;
        let Value::Object(mut m) = h.row.to_value() else {
            return None;
        };
        for k in &h.absent {
            m.remove(k);
        }
        match &h.row {
            Row::View(v) => {
                // while an override is present the GraphQL view answers it (the base value stays in the flat row)
                if let Some(Value::Object(entry)) = self
                    .views
                    .custom_application_id
                    .as_ref()
                    .and_then(|app| v.overrides.as_ref().and_then(|o| o.get(app)))
                {
                    for (k, x) in entry {
                        if m.contains_key(k) {
                            m.insert(k.clone(), x.clone());
                        }
                    }
                }
                for k in KINDS.into_iter().skip(1) {
                    m.insert(list_of(k).into(), refs(k, &self.views.children(k, &v.id)));
                }
                let groups: Vec<Value> = self
                    .views
                    .field_group_order
                    .get(&v.id)
                    .into_iter()
                    .flatten()
                    .map(|g| ref_of("ViewFieldGroup", g))
                    .collect();
                m.insert("viewFieldGroups".into(), Value::Array(groups));
                if let (Some(custom), false) = (
                    &self.views.custom_application_id,
                    h.absent.contains("applicationId"),
                ) {
                    m.insert(
                        "isCustom".into(),
                        Value::Bool(v.application_id.as_deref() == Some(custom.as_str())),
                    );
                }
            }
            Row::ViewFilter(_) => {
                // a jsonb column: the keys of an object value come back by length, then bytes
                if let Some(x) = m.get_mut("value") {
                    *x = crm_views::rows::jsonb_order(std::mem::take(x));
                }
            }
            Row::ViewField(f) if !h.absent.contains("overrides") => {
                m.insert(
                    "isOverridden".into(),
                    Value::Bool(f.overrides.as_ref().is_some_and(|o| !o.is_null())),
                );
            }
            _ => {}
        }
        Some(m)
    }

    /// The name of a view as it was written: the base value and, where the workspace's own application overrides it, that value.
    fn view_name_written(&self, id: &str) -> Option<(&str, Option<&Value>)> {
        let Row::View(v) = &self.views.get(Kind::View, id)?.row else {
            return None;
        };
        let own = self.views.custom_application_id.as_ref();
        let entry = own.and_then(|app| v.overrides.as_ref()?.get(app)?.get("name"));
        Some((v.name.as_str(), entry))
    }

    /// The views of this state whose name is not the one `other` holds, as it was written there: those a client named, when `other` is
    /// the import this state came from.
    pub fn views_named_otherwise(&self, other: &State) -> BTreeSet<String> {
        self.views
            .of_kind(Kind::View)
            .iter()
            .map(|h| h.row.id())
            .filter(|id| self.view_name_written(id) != other.view_name_written(id))
            .map(str::to_owned)
            .collect()
    }

    /// Whether the name a view shows is an override of the workspace, not its base value.
    pub fn name_is_override(&self, id: &str) -> bool {
        self.view_name_written(id)
            .is_some_and(|(_, entry)| entry.is_some_and(|n| !n.is_null()))
    }

    /// The stored top of a root field asked with `args`: stored under exactly those arguments, or derived from the rows
    /// (the roots of [`is_row_root`]), with `MinimalMetadata.views` and `collectionHashes` put back. `None` for a form that
    /// was never imported.
    pub fn top(&self, field: &str, args: &Map<String, Value>) -> Option<Value> {
        // who asks decides: see `navigation_top`
        if crate::navigation::is_root(field) {
            return None;
        }
        if is_row_root(field) {
            return self.row_root(field, args);
        }
        let stored = self.root(field, args)?;
        if field == "minimalMetadata" && args.is_empty() {
            let mut m = stored.as_object()?.clone();
            let all = self.views.of_kind(Kind::View);
            m.insert(
                "views".into(),
                Value::Array(
                    all.iter()
                        .map(|h| ref_of("MinimalView", h.row.id()))
                        .collect(),
                ),
            );
            if !self.hashes.is_empty() {
                m.insert(
                    "collectionHashes".into(),
                    Value::Array(
                        self.hashes
                            .iter()
                            .map(|(n, t)| json!({"collectionName": n, "hash": t}))
                            .collect(),
                    ),
                );
            }
            return Some(Value::Object(m));
        }
        Some(stored.clone())
    }

    /// The reference's answer to a read by id of a view row that is not there (`E.destroy.after.*`: HTTP 200,
    /// `errors[0].extensions.code` `NOT_FOUND`, `data.<root>` null): the message, for the five roots whose recording shows it
    /// (`getView`, `getViewField`, `getViewFilter`, `getViewFilterGroup`, `getViewGroup`, and `getViewFieldGroup`, which is an entity). `None` everywhere else - the id of a row that is stored, an
    /// id that is not a uuid (the reference answers a database error there), another root, a state that holds no views at all -
    /// and then the reader refuses by name as before.
    pub fn not_found(&self, field: &str, args: &Map<String, Value>) -> Option<String> {
        let text = |label: &str, id: &str| format!("{label} (id: {id}) not found");
        let label = match field {
            "getView" => "View",
            "getViewField" => "View field",
            "getViewFilter" => "View filter",
            "getViewFilterGroup" => "View filter group",
            "getViewGroup" => "View group",
            // the one message of another form (E.destroy.after.viewFieldGroups.1)
            "getViewFieldGroup" => "",
            _ => return None,
        };
        if args.len() != 1 {
            return None;
        }
        let id = args.get("id")?.as_str().filter(|i| is_uuid(i))?;
        if self.views.rows.is_empty() || self.top(field, args).is_some() {
            return None;
        }
        Some(if label.is_empty() {
            format!("View field group with id {id} not found")
        } else {
            text(label, id)
        })
    }

    fn row_root(&self, field: &str, args: &Map<String, Value>) -> Option<Value> {
        let one = |name: &str| -> Option<&str> {
            if args.len() == 1 {
                args.get(name)?.as_str()
            } else {
                None
            }
        };
        let by_id = |kind: Kind| -> Option<Value> {
            let id = one("id")?;
            self.views
                .get(kind, id)
                .map(|h| ref_of(type_of(kind), h.row.id()))
        };
        match field {
            "getViews" if args.is_empty() => {
                let mut all = self.views.of_kind(Kind::View);
                all.sort_by(|a, b| {
                    position_of(&a.row)
                        .total_cmp(&position_of(&b.row))
                        .then_with(|| a.row.id().cmp(b.row.id()))
                });
                Some(refs(Kind::View, &all))
            }
            "getView" => by_id(Kind::View),
            "getViewField" => by_id(Kind::ViewField),
            "getViewFilter" => by_id(Kind::ViewFilter),
            "getViewFilterGroup" => by_id(Kind::ViewFilterGroup),
            "getViewSort" => by_id(Kind::ViewSort),
            "getViewGroup" => by_id(Kind::ViewGroup),
            "getViewFields" => {
                let view = one("viewId")?;
                self.views.get(Kind::View, view)?;
                let mut kids = self.views.children(Kind::ViewField, view);
                kids.sort_by(|a, b| {
                    position_of(&a.row)
                        .total_cmp(&position_of(&b.row))
                        .then_with(|| a.row.id().cmp(b.row.id()))
                });
                Some(refs(Kind::ViewField, &kids))
            }
            "getViewFilters" if args.is_empty() => Some(refs(
                Kind::ViewFilter,
                &self.views.of_kind(Kind::ViewFilter),
            )),
            "getViewFilterGroups" if args.is_empty() => Some(refs(
                Kind::ViewFilterGroup,
                &self.views.of_kind(Kind::ViewFilterGroup),
            )),
            "getViewSorts" if args.is_empty() => {
                Some(refs(Kind::ViewSort, &self.views.of_kind(Kind::ViewSort)))
            }
            "getViewGroups" if args.is_empty() => {
                Some(refs(Kind::ViewGroup, &self.views.of_kind(Kind::ViewGroup)))
            }
            _ => None,
        }
    }

    // ---- applying a write ------------------------------------------------------------------------------------------------

    /// The state after the effects of a write of the rule: its removes, its puts (a row that is put keeps its place, a new row takes
    /// the next one; a key that was absent and is `None` still is), the new tokens of the collections whose hash moves, and
    /// the revision one higher. Effects that change nothing (no put, no remove, no hash move) give the state as it is, its
    /// revision untouched. An effect that does not fit the state (a row to remove that is not there, a collection that has no
    /// token, a child whose view is not there after all) is an error and the caller keeps the state it has.
    pub fn apply_effects(&self, effects: &Effects) -> Result<State, StateError> {
        if effects.puts.is_empty() && effects.removes.is_empty() && effects.hash_moves.is_empty() {
            return Ok(self.clone());
        }
        let mut next = self.clone();
        for (kind, id) in &effects.removes {
            if *kind == Kind::ViewFieldGroup {
                let key = EntityKey {
                    type_name: "ViewFieldGroup".into(),
                    id: id.clone(),
                };
                if next.entities.remove(&key).is_none() {
                    return Err(StateError::Stored(format!(
                        "remove: the view field group {id} is not stored"
                    )));
                }
                for list in next.views.field_group_order.values_mut() {
                    list.retain(|g| g != id);
                }
                continue;
            }
            if next.views.rows.remove(&(*kind, id.clone())).is_none() {
                return Err(StateError::Stored(format!(
                    "remove: the {} {id} is not stored",
                    kind.name()
                )));
            }
            if *kind == Kind::View {
                next.views.field_group_order.remove(id);
                next.views.named.remove(id);
            }
        }
        for row in &effects.puts {
            let key = (row.kind(), row.id().to_string());
            let flat_keys = flat_keys(row.kind());
            let none_keys: BTreeSet<String> = match row.to_value() {
                Value::Object(m) => m
                    .into_iter()
                    .filter(|(_, v)| v.is_null())
                    .map(|(k, _)| k)
                    .collect(),
                _ => BTreeSet::new(),
            };
            let absent: BTreeSet<String> = match next.views.rows.get(&key) {
                Some(old) => old
                    .absent
                    .iter()
                    .filter(|k| none_keys.contains(*k))
                    .cloned()
                    .collect(),
                None => BTreeSet::new(),
            };
            debug_assert!(absent.iter().all(|k| flat_keys.contains(k)));
            // one stored order, the order the rows were made in (WP-064, the supervisor's decision after the first live run): a row's
            // place is given when it is created and no update moves it, for every kind
            let ord = match next.views.rows.get(&key) {
                Some(old) => old.ord,
                None => {
                    let o = next.views.next_ord;
                    next.views.next_ord += 1;
                    o
                }
            };
            let view_id = match row {
                Row::View(v) => Some(v.id.clone()),
                _ => None,
            };
            next.views.rows.insert(
                key,
                Held {
                    ord,
                    row: row.clone(),
                    absent,
                },
            );
            if let Some(id) = view_id {
                if self.view_name_written(&id) != next.view_name_written(&id) {
                    next.views.named.insert(id);
                }
            }
        }
        for (collection, token) in &effects.hash_moves {
            match next.hashes.iter_mut().find(|(c, _)| c == collection) {
                Some(slot) => slot.1 = token.clone(),
                None => {
                    return Err(StateError::Stored(format!(
                        "the hash of {collection} moves and the state holds no token for it"
                    )))
                }
            }
        }
        next.check_links()?;
        next.revision += 1;
        Ok(next)
    }

    /// Every child names a view that is there, and every view field group of a view's list is an entity.
    pub fn check_links(&self) -> Result<(), StateError> {
        for ((kind, id), h) in &self.views.rows {
            if let Some(v) = view_id_of(&h.row) {
                if self.views.get(Kind::View, v).is_none() {
                    return Err(StateError::Stored(format!(
                        "the {} {id} belongs to the view {v}, which is not stored",
                        kind.name()
                    )));
                }
            }
        }
        for (view, groups) in &self.views.field_group_order {
            if self.views.get(Kind::View, view).is_none() {
                return Err(StateError::Stored(format!(
                    "view field groups are listed for the view {view}, which is not stored"
                )));
            }
            for g in groups {
                if self.entity("ViewFieldGroup", g).is_none() {
                    return Err(StateError::Stored(format!(
                        "the view field group {g} of the view {view} is not stored"
                    )));
                }
            }
        }
        Ok(())
    }

    /// One write end to end, pure: the rule on what [`State::stored_for`] and [`State::meta_for`] give, and, when it makes
    /// effects, the state after them. A refusal and an `unsupported` give back no state: the caller keeps the one it has,
    /// its revision untouched.
    pub fn write(
        &self,
        rules: &crm_views::Rules,
        caller: &crm_views::Caller,
        context: &crm_views::Context,
        readable: &dyn Fn(&str) -> bool,
        mutation: crm_views::Mutation<'_>,
        source: &mut dyn crm_views::Source,
    ) -> Result<Written, StateError> {
        let stored = self.stored_for(mutation.variables);
        let meta = self.meta_for(readable);
        Ok(
            match crm_views::apply(rules, caller, context, &meta, &stored, mutation, source) {
                crm_views::Outcome::Effects(mut effects) => {
                    // the items of a destroyed view go with it, and nobody is told (doc 23, section 8)
                    let views = effects.removes.iter().filter(|(k, _)| *k == Kind::View);
                    let items: Vec<_> = views.flat_map(|(_, v)| self.items_of_view(v)).collect();
                    effects.removes.extend(items);
                    Written::Applied {
                        state: Box::new(self.apply_effects(&effects)?),
                        effects,
                    }
                }
                crm_views::Outcome::Refusal(r) => Written::Refused(r),
                crm_views::Outcome::Unsupported(u) => Written::Unsupported(u),
            },
        )
    }

    // ---- what the rule needs ---------------------------------------------------------------------------------------------

    /// The `Stored` the rule needs for a mutation with these variables: every view and every row whose id the request names
    /// (a row names its view too), each view with all its children and its view field groups, and the ids of the views that a
    /// stored navigation item or a widget of a page layout points at.
    pub fn stored_for(&self, variables: &Value) -> Stored {
        let mut ids: BTreeSet<String> = BTreeSet::new();
        collect_uuids(variables, &mut ids);
        let mut views: BTreeSet<String> = BTreeSet::new();
        let mut named: Vec<(Kind, String)> = Vec::new();
        for id in &ids {
            for kind in KINDS {
                if let Some(h) = self.views.get(kind, id) {
                    if kind == Kind::View {
                        views.insert(id.clone());
                    } else {
                        named.push((kind, id.clone()));
                        if let Some(v) = view_id_of(&h.row) {
                            views.insert(v.to_string());
                        }
                    }
                }
            }
        }
        let mut s = Stored::default();
        let mut seen: BTreeSet<(Kind, String)> = BTreeSet::new();
        let mut take = |h: &Held, s: &mut Stored| {
            if !seen.insert((h.row.kind(), h.row.id().to_string())) {
                return;
            }
            match &h.row {
                Row::View(r) => s.views.push(r.clone()),
                Row::ViewField(r) => s.view_fields.push(r.clone()),
                Row::ViewFilter(r) => s.view_filters.push(r.clone()),
                Row::ViewFilterGroup(r) => s.view_filter_groups.push(r.clone()),
                Row::ViewSort(r) => s.view_sorts.push(r.clone()),
                Row::ViewGroup(r) => s.view_groups.push(r.clone()),
                Row::NavigationMenuItem(_) => {}
            }
        };
        for v in &views {
            if let Some(h) = self.views.get(Kind::View, v) {
                take(h, &mut s);
            }
            for kind in KINDS.into_iter().skip(1) {
                for h in self.views.children(kind, v) {
                    take(h, &mut s);
                }
            }
            for g in self.views.field_group_order.get(v).into_iter().flatten() {
                if let Some(doc) = self.entity("ViewFieldGroup", g) {
                    s.view_field_groups.push(group_ref(g, v, doc));
                }
            }
        }
        for (kind, id) in &named {
            if let Some(h) = self.views.get(*kind, id) {
                take(h, &mut s);
            }
        }
        let pointed = self.pointed_at();
        s.pointed_at = views.into_iter().filter(|v| pointed.contains(v)).collect();
        s
    }

    /// The views that a navigation item of an application (`viewId`) or a widget of a page layout (`viewId` anywhere in its
    /// configuration) points at. The items the workspace made are not among them: they go with the view.
    pub fn pointed_at(&self) -> BTreeSet<String> {
        let mut out: BTreeSet<String> = self
            .navigation_items()
            .filter(|item| !self.is_own(item))
            .filter_map(|item| item.view_id.clone())
            .collect();
        for (k, doc) in &self.entities {
            if k.type_name == "PageLayoutWidget" {
                if let Some(c) = doc.get("configuration") {
                    view_ids_in(c, &mut out);
                }
            }
        }
        out
    }

    /// What the rule is told about fields and objects: from the stored `Field` and `Object` entities. A field or an object
    /// whose needed key is missing or differs by where it was seen is left out (the rule then refuses by name). `readable`
    /// says per object id whether the caller may read its records.
    pub fn meta_for(&self, readable: &dyn Fn(&str) -> bool) -> Meta {
        let mut meta = Meta::default();
        let plain = |doc: &'_ Map<String, Value>, key: &str| -> Option<Value> {
            let v = doc.get(key)?;
            if v.get("$variants").is_some() {
                None
            } else {
                Some(v.clone())
            }
        };
        for (k, doc) in &self.entities {
            match k.type_name.as_str() {
                "Field" => {
                    let (Some(Value::String(object)), Some(Value::String(ty))) =
                        (plain(doc, "objectMetadataId"), plain(doc, "type"))
                    else {
                        continue;
                    };
                    let options = match plain(doc, "options") {
                        Some(Value::Array(a)) => a
                            .iter()
                            .filter_map(|o| o.get("value").and_then(Value::as_str))
                            .map(str::to_string)
                            .collect(),
                        _ => Vec::new(),
                    };
                    let relation = plain(doc, "relation");
                    let relation_type = relation
                        .as_ref()
                        .and_then(|r| r.get("type").and_then(Value::as_str).map(str::to_string));
                    let relation_target_object_id = relation.as_ref().and_then(|r| {
                        r.get("targetObjectMetadata")?
                            .get("id")?
                            .as_str()
                            .map(str::to_string)
                    });
                    meta.fields.insert(
                        k.id.clone(),
                        FieldMeta {
                            object_metadata_id: object,
                            field_type: ty,
                            universal_identifier: plain(doc, "universalIdentifier")
                                .and_then(|v| v.as_str().map(str::to_string)),
                            options,
                            relation_type,
                            relation_target_object_id,
                            is_active: plain(doc, "isActive") == Some(Value::Bool(true)),
                        },
                    );
                }
                "Object" => {
                    let label = match plain(doc, "labelIdentifierFieldMetadataId") {
                        Some(Value::String(s)) => Some(s),
                        Some(Value::Null) => None,
                        _ => continue,
                    };
                    meta.objects.insert(
                        k.id.clone(),
                        ObjectMeta {
                            label_identifier_field_metadata_id: label,
                            index_view_id: None,
                            readable: readable(&k.id),
                        },
                    );
                }
                _ => {}
            }
        }
        for h in self.views.of_kind(Kind::View) {
            if let Row::View(v) = &h.row {
                if v.key.as_deref() == Some("INDEX") {
                    if let Some(o) = meta.objects.get_mut(&v.object_metadata_id) {
                        if o.index_view_id.is_none() {
                            o.index_view_id = Some(v.id.clone());
                        }
                    }
                }
            }
        }
        meta
    }

    // ---- the rows as the store keeps them ---------------------------------------------------------------------------------

    /// The state as rows to store (the format of [`StoredState`]).
    pub fn to_stored(&self) -> StoredState {
        let mut view_rows: Vec<StoredViewRow> = Vec::new();
        for ((kind, id), h) in &self.views.rows {
            let mut m = match h.row.to_value() {
                Value::Object(m) => m,
                _ => Map::new(),
            };
            for k in &h.absent {
                m.remove(k);
            }
            view_rows.push(StoredViewRow {
                kind: kind.name().to_string(),
                id: id.clone(),
                ord: h.ord,
                text: Value::Object(m).to_string(),
            });
        }
        StoredState {
            format: STATE_FORMAT,
            entities: self
                .entities
                .iter()
                .map(|(k, d)| (k.type_name.clone(), k.id.clone(), State::entity_text(d)))
                .collect(),
            roots: self
                .roots
                .iter()
                .map(|(k, v)| (k.field.clone(), k.args.clone(), v.to_string()))
                .collect(),
            view_rows,
            hashes: self.hashes.clone(),
            control: StoredControl {
                revision: self.revision,
                next_ord: self.views.next_ord,
                custom_application_id: self.views.custom_application_id.clone(),
                field_group_order: self
                    .views
                    .field_group_order
                    .iter()
                    .map(|(v, g)| (v.clone(), g.clone()))
                    .collect(),
                named: self.views.named.iter().cloned().collect(),
            },
        }
    }

    /// The state from stored rows. A store of another format is refused by name (no converter: import the state again).
    pub fn from_stored(stored: StoredState) -> Result<State, StateError> {
        if stored.format != STATE_FORMAT {
            return Err(StateError::Stored(format!(
                "the stored state is of format {}, this build reads format {STATE_FORMAT}: import the state again (crm-import --state-only) from a {} reference, or, if it is of format 4 or 5, fill it (crm-import --fill-definitions)",
                stored.format, crm_views::rows::ROWS_RELEASE
            )));
        }
        let mut st = State::from_rows(stored.entities, stored.roots)?;
        for r in stored.view_rows {
            let kind = Kind::from_name(&r.kind)
                .filter(|k| STORED_KINDS.contains(k))
                .ok_or_else(|| {
                    StateError::Stored(format!("view row {}: unknown kind {}", r.id, r.kind))
                })?;
            let Value::Object(map) = serde_json::from_str::<Value>(&r.text)
                .map_err(|e| StateError::Stored(format!("{} {}: {e}", r.kind, r.id)))?
            else {
                return Err(StateError::Stored(format!(
                    "{} {} is not an object",
                    r.kind, r.id
                )));
            };
            let absent: BTreeSet<String> = flat_keys(kind)
                .into_iter()
                .filter(|k| !map.contains_key(k))
                .collect();
            let row = Row::from_value(kind, Value::Object(map))
                .map_err(|e| StateError::Stored(format!("{} {}: {e}", r.kind, r.id)))?;
            if row.id() != r.id {
                return Err(StateError::Stored(format!(
                    "{} {}: the row has another id",
                    r.kind, r.id
                )));
            }
            st.views.rows.insert(
                (kind, r.id),
                Held {
                    ord: r.ord,
                    row,
                    absent,
                },
            );
        }
        st.hashes = stored.hashes;
        st.revision = stored.control.revision;
        st.views.next_ord = stored.control.next_ord;
        st.views.custom_application_id = stored.control.custom_application_id;
        st.views.field_group_order = stored.control.field_group_order.into_iter().collect();
        st.views.named = stored.control.named.into_iter().collect();
        if st.views.rows.values().any(|h| h.ord >= st.views.next_ord) {
            return Err(StateError::Stored(
                "a view row has a place in the order beyond the counter".into(),
            ));
        }
        st.check_links()?;
        Ok(st)
    }
}

/// What [`State::write`] came to.
#[derive(Debug)]
pub enum Written {
    /// The rule made effects: the state after them (its revision one higher where they change anything), and the effects
    /// (the answer, the frames of events, the hashes that moved).
    Applied { state: Box<State>, effects: Effects },
    /// The reference's words for a refusal; nothing changed.
    Refused(crm_views::Refusal),
    /// Refused by name; nothing changed.
    Unsupported(crm_views::Unsupported),
}

/// One view row as stored: its kind (`view`, `viewField`, ...), id, place in the physical order, and the flat row as JSON
/// text with only the keys the import had (the key order of the row type).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StoredViewRow {
    pub kind: String,
    pub id: String,
    pub ord: u64,
    pub text: String,
}

/// What a state needs besides its rows.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct StoredControl {
    /// The state revision: one more for every applied write.
    pub revision: u64,
    /// The next place in the physical order.
    pub next_ord: u64,
    pub custom_application_id: Option<String>,
    /// Per view, the ids of its view field groups in physical order.
    pub field_group_order: Vec<(String, Vec<String>)>,
    /// The views named by a write since the import, in the order of their ids.
    pub named: Vec<String>,
}

/// The rows of the state as the store keeps them (stage 2b writes them in one transaction). Everything that is not a view
/// keeps the format of format 1: `entities` are (type, id, text) and `roots` are (field, canonical arguments, text), text
/// being JSON with the key order kept; the `minimalMetadata` root no longer holds `views` and `collectionHashes`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StoredState {
    pub format: u32,
    pub entities: Vec<(String, String, String)>,
    pub roots: Vec<(String, String, String)>,
    pub view_rows: Vec<StoredViewRow>,
    /// (collection name, token) in the order the reference lists the collections.
    pub hashes: Vec<(String, String)>,
    pub control: StoredControl,
}

fn collect_uuids(v: &Value, out: &mut BTreeSet<String>) {
    match v {
        Value::String(s) if is_uuid(s) => {
            out.insert(s.clone());
        }
        Value::Array(a) => a.iter().for_each(|x| collect_uuids(x, out)),
        Value::Object(m) => m.values().for_each(|x| collect_uuids(x, out)),
        _ => {}
    }
}

fn is_uuid(s: &str) -> bool {
    s.len() == 36
        && s.bytes().enumerate().all(|(i, c)| {
            if [8, 13, 18, 23].contains(&i) {
                c == b'-'
            } else {
                c.is_ascii_hexdigit()
            }
        })
}

fn view_ids_in(v: &Value, out: &mut BTreeSet<String>) {
    match v {
        Value::Object(m) => {
            for (k, x) in m {
                match (k.as_str(), x) {
                    ("viewId", Value::String(s)) => {
                        out.insert(s.clone());
                    }
                    _ => view_ids_in(x, out),
                }
            }
        }
        Value::Array(a) => a.iter().for_each(|x| view_ids_in(x, out)),
        _ => {}
    }
}

fn group_ref(id: &str, view: &str, doc: &Map<String, Value>) -> ViewFieldGroupRef {
    let mut rest = doc.clone();
    for k in ["id", "viewId", "viewFields"] {
        rest.remove(k);
    }
    ViewFieldGroupRef {
        id: id.to_string(),
        view_id: view.to_string(),
        rest,
    }
}
