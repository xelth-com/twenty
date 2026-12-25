//! The stored rows (WP-064 decision 6: one stored truth), in the shape of v2.74.0 (WP-071 stage 2).
//!
//! A view and each of its children is **one flat row**, with the keys of the flat entity the reference puts in its events. The GraphQL
//! answer, the flat row of an event and the state reads are all produced from that row: `serde_json::to_value` of it IS the flat row;
//! the GraphQL object is the same keys (the frontend selects some of them) and, for a view, its six lists.
//!
//! v2.65.1 against v2.59.3 (`docs/upstream/16-v2.65.1-contract-diff.md` 1.4, the schema is the authority): a view has no `deletedAt` and no
//! `visibility`, and has `isPrivate`, `presetFilter`, `listPinnedFieldMetadataId`; a view field has `relationScope` and `label`; a sort has
//! `relationTargetFieldMetadataId`; none of the children has `deletedAt`. What the write rule does with these rows is not recorded on this
//! release (stage 6): see `apply` and `docs/notes/v2.65.1-state.md`. v2.74.0 adds `conditionalAvailability` to a view field (`docs/upstream/19`).
//!
//! Keys a source of the import does not have are `Option` and `None` after an import (`applicationId`, `universalIdentifier` and
//! `workspaceId` of the children, `isSystemSideEffect`, `overrides`, `openRecordIn`, ...); the held row keeps a note of which.

use serde::{Deserialize, Serialize};

/// The release whose rows these are. A rule whose data file was recorded on another one is not applied to them (`apply`).
pub const ROWS_RELEASE: &str = "v2.74.0";
use serde_json::{Map, Value};

/// The kinds of stored rows: a view, what it holds, and the navigation menu items. The names are the reference's `metadataName`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    View,
    ViewField,
    ViewFilter,
    ViewFilterGroup,
    ViewSort,
    ViewGroup,
    ViewFieldGroup,
    /// Not a row of a view: written by the rule of [`crate::navigation`] (WP-075).
    NavigationMenuItem,
}

impl Kind {
    /// The `metadataName` of the events and the key of the data file.
    pub fn name(self) -> &'static str {
        match self {
            Kind::View => "view",
            Kind::ViewField => "viewField",
            Kind::ViewFilter => "viewFilter",
            Kind::ViewFilterGroup => "viewFilterGroup",
            Kind::ViewSort => "viewSort",
            Kind::ViewGroup => "viewGroup",
            Kind::ViewFieldGroup => "viewFieldGroup",
            Kind::NavigationMenuItem => "navigationMenuItem",
        }
    }

    pub fn from_name(name: &str) -> Option<Kind> {
        [
            Kind::View,
            Kind::ViewField,
            Kind::ViewFilter,
            Kind::ViewFilterGroup,
            Kind::ViewSort,
            Kind::ViewGroup,
            Kind::ViewFieldGroup,
            Kind::NavigationMenuItem,
        ]
        .into_iter()
        .find(|k| k.name() == name)
    }
}

fn ser_num<S: serde::Serializer>(v: &f64, s: S) -> Result<S::Ok, S::Error> {
    if v.fract() == 0.0 && v.abs() < 9.0e15 {
        s.serialize_i64(*v as i64)
    } else {
        s.serialize_f64(*v)
    }
}

fn ser_opt_num<S: serde::Serializer>(v: &Option<f64>, s: S) -> Result<S::Ok, S::Error> {
    match v {
        Some(x) => ser_num(x, s),
        None => s.serialize_none(),
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ViewRow {
    pub id: String,
    pub name: String,
    pub object_metadata_id: String,
    #[serde(rename = "type")]
    pub view_type: String,
    #[serde(default)]
    pub key: Option<String>,
    pub icon: String,
    #[serde(serialize_with = "ser_num")]
    pub position: f64,
    pub is_compact: bool,
    #[serde(default)]
    pub open_record_in: Option<String>,
    #[serde(default)]
    pub kanban_aggregate_operation: Option<String>,
    #[serde(default)]
    pub kanban_aggregate_operation_field_metadata_id: Option<String>,
    #[serde(default)]
    pub main_group_by_field_metadata_id: Option<String>,
    pub should_hide_empty_groups: bool,
    pub should_display_groups_as_tabs: bool,
    #[serde(default, serialize_with = "ser_opt_num")]
    pub kanban_column_width: Option<f64>,
    pub group_load_limit: i64,
    #[serde(default)]
    pub any_field_filter_value: Option<String>,
    #[serde(default)]
    pub calendar_layout: Option<String>,
    #[serde(default)]
    pub calendar_field_metadata_id: Option<String>,
    #[serde(default)]
    pub calendar_end_field_metadata_id: Option<String>,
    #[serde(default)]
    pub list_pinned_field_metadata_id: Option<String>,
    #[serde(default)]
    pub preset_filter: Option<String>,
    pub is_private: bool,
    #[serde(default)]
    pub created_by_user_workspace_id: Option<String>,
    #[serde(default = "yes")]
    pub is_active: bool,
    #[serde(default)]
    pub is_system_side_effect: Option<bool>,
    #[serde(default)]
    pub created_at: Option<String>,
    #[serde(default)]
    pub updated_at: Option<String>,
    #[serde(default)]
    pub application_id: Option<String>,
    #[serde(default)]
    pub universal_identifier: Option<String>,
    #[serde(default)]
    pub workspace_id: Option<String>,
    /// A write of `name`, `icon` or `isCompact` to an INDEX view is written here, keyed by the workspace's custom application, and the
    /// base columns stay (WP-064 stage 2b-3 for the name, 2b-3b for the other two, `index/`). Present only when the view has one; the flat
    /// row of an event never has this key (the event's rows are the view with the override applied).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub overrides: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub universal_overrides: Option<Value>,
}

fn yes() -> bool {
    true
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ViewFieldRow {
    pub id: String,
    pub view_id: String,
    pub field_metadata_id: String,
    pub is_visible: bool,
    pub is_canonical: bool,
    #[serde(serialize_with = "ser_num")]
    pub position: f64,
    #[serde(serialize_with = "ser_num")]
    pub size: f64,
    #[serde(default)]
    pub aggregate_operation: Option<String>,
    #[serde(default)]
    pub view_field_group_id: Option<String>,
    #[serde(default)]
    pub relation_target_field_metadata_id: Option<String>,
    /// The scope of a relation column (v2.65.1): an object of `filters`, `filterGroups`, `sorts`, `limit`, `aggregateOperation`, kept as the
    /// reference gives it.
    #[serde(default)]
    pub relation_scope: Option<Value>,
    #[serde(default)]
    pub label: Option<String>,
    /// A tree of conditions (v2.74.0), kept as the reference gives it.
    #[serde(default)]
    pub conditional_availability: Option<Value>,
    #[serde(default = "yes")]
    pub is_active: bool,
    #[serde(default)]
    pub is_system_side_effect: Option<bool>,
    #[serde(default)]
    pub overrides: Option<Value>,
    #[serde(default)]
    pub created_at: Option<String>,
    #[serde(default)]
    pub updated_at: Option<String>,
    #[serde(default)]
    pub application_id: Option<String>,
    #[serde(default)]
    pub universal_identifier: Option<String>,
    #[serde(default)]
    pub workspace_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ViewFilterRow {
    pub id: String,
    pub view_id: String,
    pub field_metadata_id: String,
    pub operand: String,
    pub value: Value,
    #[serde(default)]
    pub view_filter_group_id: Option<String>,
    #[serde(default, serialize_with = "ser_opt_num")]
    pub position_in_view_filter_group: Option<f64>,
    #[serde(default)]
    pub sub_field_name: Option<String>,
    #[serde(default)]
    pub relation_target_field_metadata_id: Option<String>,
    #[serde(default)]
    pub created_at: Option<String>,
    #[serde(default)]
    pub updated_at: Option<String>,
    #[serde(default)]
    pub application_id: Option<String>,
    #[serde(default)]
    pub universal_identifier: Option<String>,
    #[serde(default)]
    pub workspace_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ViewFilterGroupRow {
    pub id: String,
    pub view_id: String,
    #[serde(default)]
    pub parent_view_filter_group_id: Option<String>,
    pub logical_operator: String,
    #[serde(default, serialize_with = "ser_opt_num")]
    pub position_in_view_filter_group: Option<f64>,
    #[serde(default)]
    pub created_at: Option<String>,
    #[serde(default)]
    pub updated_at: Option<String>,
    #[serde(default)]
    pub application_id: Option<String>,
    #[serde(default)]
    pub universal_identifier: Option<String>,
    #[serde(default)]
    pub workspace_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ViewSortRow {
    pub id: String,
    pub view_id: String,
    pub field_metadata_id: String,
    pub direction: String,
    #[serde(default)]
    pub sub_field_name: Option<String>,
    #[serde(default)]
    pub relation_target_field_metadata_id: Option<String>,
    #[serde(default)]
    pub created_at: Option<String>,
    #[serde(default)]
    pub updated_at: Option<String>,
    #[serde(default)]
    pub application_id: Option<String>,
    #[serde(default)]
    pub universal_identifier: Option<String>,
    #[serde(default)]
    pub workspace_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ViewGroupRow {
    pub id: String,
    pub view_id: String,
    pub field_value: String,
    pub is_visible: bool,
    #[serde(serialize_with = "ser_num")]
    pub position: f64,
    #[serde(default)]
    pub created_at: Option<String>,
    #[serde(default)]
    pub updated_at: Option<String>,
    #[serde(default)]
    pub application_id: Option<String>,
    #[serde(default)]
    pub universal_identifier: Option<String>,
    #[serde(default)]
    pub workspace_id: Option<String>,
}

/// A view field group: only what the rule needs (the group of a view field must exist; a destroyed view takes its groups with it).
/// View field groups are not edited here (WP-064 decision 1).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ViewFieldGroupRef {
    pub id: String,
    pub view_id: String,
    /// The rest of the stored group (name, position, isVisible, times): kept to answer, never read by the rule.
    #[serde(flatten)]
    pub rest: Map<String, Value>,
}

/// A navigation menu item, its keys in the order of the reference's events. The columns are the stored ones: what an item of an
/// application shows is these with `overrides` applied ([`NavigationMenuItemRow::effective`]).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NavigationMenuItemRow {
    #[serde(rename = "type")]
    pub item_type: String,
    #[serde(serialize_with = "ser_num")]
    pub position: f64,
    #[serde(default)]
    pub parent_id: Option<String>,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub link: Option<String>,
    #[serde(default)]
    pub native_page_key: Option<String>,
    #[serde(default)]
    pub built_in_section_key: Option<String>,
    #[serde(default)]
    pub visible_item_limit: Option<i64>,
    #[serde(default)]
    pub conditional_availability: Option<Value>,
    #[serde(default)]
    pub icon: Option<String>,
    #[serde(default)]
    pub color: Option<String>,
    #[serde(default)]
    pub created_at: Option<String>,
    #[serde(default)]
    pub updated_at: Option<String>,
    #[serde(default)]
    pub view_id: Option<String>,
    #[serde(default)]
    pub user_workspace_id: Option<String>,
    #[serde(default)]
    pub target_record_id: Option<String>,
    #[serde(default)]
    pub target_object_metadata_id: Option<String>,
    #[serde(default)]
    pub page_layout_id: Option<String>,
    #[serde(default)]
    pub agent_chat_channel_id: Option<String>,
    #[serde(default)]
    pub workflow_id: Option<String>,
    #[serde(default)]
    pub agent_id: Option<String>,
    #[serde(default = "yes")]
    pub is_active: bool,
    pub id: String,
    #[serde(default)]
    pub workspace_id: Option<String>,
    #[serde(default)]
    pub application_id: Option<String>,
    #[serde(default)]
    pub universal_identifier: Option<String>,
    /// What the workspace changed of an item of an application, by the universal identifier of the custom application.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub overrides: Option<Value>,
}

/// The properties of an item that `overrides` can hold.
pub const NAVIGATION_OVERRIDABLE: [&str; 2] = ["conditionalAvailability", "isActive"];

impl NavigationMenuItemRow {
    /// The item as the reference shows it: the overrides applied, and no `overrides` key.
    pub fn effective(&self) -> NavigationMenuItemRow {
        let mut row = self.clone();
        let entries = row.overrides.take();
        for entry in entries
            .iter()
            .filter_map(Value::as_object)
            .flat_map(Map::values)
        {
            if let Some(x) = entry.get("conditionalAvailability") {
                row.conditional_availability = (!x.is_null()).then(|| x.clone());
            }
            if let Some(x) = entry.get("isActive").and_then(Value::as_bool) {
                row.is_active = x;
            }
        }
        row
    }

    /// The item in the shape of the GraphQL type (its two deprecated or renamed fields included).
    pub fn answer(&self) -> Value {
        let row = self.effective();
        let mut v = serde_json::to_value(&row).unwrap_or(Value::Null);
        if let Value::Object(m) = &mut v {
            m.insert("folderId".into(), serde_json::json!(row.parent_id));
            m.insert(
                "inboxChannelId".into(),
                serde_json::json!(row.agent_chat_channel_id),
            );
            if let Some(c) = row.conditional_availability {
                m.insert("conditionalAvailability".into(), jsonb_order(c));
            }
        }
        v
    }
}

/// One stored row of any kind.
#[derive(Clone, Debug, PartialEq)]
#[allow(clippy::large_enum_variant)] // a view row is the largest by far (its two override keys); boxing it is a change of the row API of its own
pub enum Row {
    View(ViewRow),
    ViewField(ViewFieldRow),
    ViewFilter(ViewFilterRow),
    ViewFilterGroup(ViewFilterGroupRow),
    ViewSort(ViewSortRow),
    ViewGroup(ViewGroupRow),
    NavigationMenuItem(NavigationMenuItemRow),
}

impl Row {
    pub fn kind(&self) -> Kind {
        match self {
            Row::View(_) => Kind::View,
            Row::ViewField(_) => Kind::ViewField,
            Row::ViewFilter(_) => Kind::ViewFilter,
            Row::ViewFilterGroup(_) => Kind::ViewFilterGroup,
            Row::ViewSort(_) => Kind::ViewSort,
            Row::ViewGroup(_) => Kind::ViewGroup,
            Row::NavigationMenuItem(_) => Kind::NavigationMenuItem,
        }
    }

    pub fn id(&self) -> &str {
        match self {
            Row::View(r) => &r.id,
            Row::ViewField(r) => &r.id,
            Row::ViewFilter(r) => &r.id,
            Row::ViewFilterGroup(r) => &r.id,
            Row::ViewSort(r) => &r.id,
            Row::ViewGroup(r) => &r.id,
            Row::NavigationMenuItem(r) => &r.id,
        }
    }

    /// The flat row: the keys of the flat entity of an event.
    pub fn to_value(&self) -> Value {
        let v = match self {
            Row::View(r) => serde_json::to_value(r),
            Row::ViewField(r) => serde_json::to_value(r),
            Row::ViewFilter(r) => serde_json::to_value(r),
            Row::ViewFilterGroup(r) => serde_json::to_value(r),
            Row::ViewSort(r) => serde_json::to_value(r),
            Row::ViewGroup(r) => serde_json::to_value(r),
            Row::NavigationMenuItem(r) => serde_json::to_value(r),
        };
        v.unwrap_or(Value::Null)
    }

    /// Reads a flat (or GraphQL-shaped) object as a row of the kind.
    pub fn from_value(kind: Kind, v: Value) -> Result<Row, serde_json::Error> {
        Ok(match kind {
            Kind::View => Row::View(serde_json::from_value(v)?),
            Kind::ViewField => Row::ViewField(serde_json::from_value(v)?),
            Kind::ViewFilter => Row::ViewFilter(serde_json::from_value(v)?),
            Kind::ViewFilterGroup => Row::ViewFilterGroup(serde_json::from_value(v)?),
            Kind::ViewSort => Row::ViewSort(serde_json::from_value(v)?),
            Kind::ViewGroup => Row::ViewGroup(serde_json::from_value(v)?),
            Kind::NavigationMenuItem => Row::NavigationMenuItem(serde_json::from_value(v)?),
            Kind::ViewFieldGroup => {
                return Err(serde::de::Error::custom(
                    "view field groups are not rows of this rule",
                ))
            }
        })
    }
}

/// The rows the rule needs to see, all of one workspace. The caller fills in every row that the mutation can name: the view, all that
/// belongs to it, every row whose id the request carries (to know an id is taken, or that a filter group of another view exists), the
/// INDEX view of the object is in [`crate::Meta`].
#[derive(Clone, Debug, Default)]
pub struct Stored {
    pub views: Vec<ViewRow>,
    pub view_fields: Vec<ViewFieldRow>,
    pub view_filters: Vec<ViewFilterRow>,
    pub view_filter_groups: Vec<ViewFilterGroupRow>,
    pub view_sorts: Vec<ViewSortRow>,
    pub view_groups: Vec<ViewGroupRow>,
    pub view_field_groups: Vec<ViewFieldGroupRef>,
    /// Ids of views that a navigation item or a widget of a page layout points at (doc 14 open 1).
    pub pointed_at: std::collections::BTreeSet<String>,
}

impl Stored {
    pub fn view(&self, id: &str) -> Option<&ViewRow> {
        self.views.iter().find(|v| v.id == id)
    }

    /// Whether any row of any kind has the id.
    pub fn id_taken(&self, id: &str) -> bool {
        self.views.iter().any(|r| r.id == id)
            || self.view_fields.iter().any(|r| r.id == id)
            || self.view_filters.iter().any(|r| r.id == id)
            || self.view_filter_groups.iter().any(|r| r.id == id)
            || self.view_sorts.iter().any(|r| r.id == id)
            || self.view_groups.iter().any(|r| r.id == id)
            || self.view_field_groups.iter().any(|r| r.id == id)
    }
}

/// A flat row with some keys changed: the keys named in `patch` are set, nothing else, and the result must still be a row.
pub fn patched(row: &Row, patch: &Map<String, Value>) -> Result<Row, serde_json::Error> {
    let mut v = row.to_value();
    if let Value::Object(m) = &mut v {
        for (k, x) in patch {
            m.insert(k.clone(), x.clone());
        }
    }
    Row::from_value(row.kind(), v)
}

/// A json value as the reference's jsonb column gives it back in an ANSWER (the GraphQL answer and the reads; an event carries the value as it was
/// sent, recorded `G.filter.create-relation`): the keys of every object by length, then bytes. Lists keep their order.
pub fn jsonb_order(v: Value) -> Value {
    match v {
        Value::Object(m) => {
            let mut entries: Vec<(String, Value)> = m.into_iter().collect();
            entries.sort_by(|a, b| {
                a.0.len()
                    .cmp(&b.0.len())
                    .then_with(|| a.0.as_bytes().cmp(b.0.as_bytes()))
            });
            Value::Object(
                entries
                    .into_iter()
                    .map(|(k, x)| (k, jsonb_order(x)))
                    .collect(),
            )
        }
        Value::Array(a) => Value::Array(a.into_iter().map(jsonb_order).collect()),
        other => other,
    }
}
