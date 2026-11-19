//! A selection set -> the plan of what to read (the keys to show, the
//! many-to-one relations to load) and the shaping of stored documents into
//! the answer, in the order selected.
//!
//! The reference's answer follows the selection: keys in the order asked,
//! nested aliases collapsing onto the field name (so an alias below the root
//! is refused here, not guessed), a missing value as `null`, `__typename`
//! wherever asked. Plain fields and composites go through
//! [`crate::document::present`]. A many-to-one relation is a record of the
//! target object, loaded by its id by the caller; one-to-many relations are
//! refused (the reference gives their rows in no stated order).

use std::collections::HashMap;

use graphql_parser::query::{Field, Selection, SelectionSet};
use serde_json::{Map, Value};
use uuid::Uuid;

use crate::aggregate::{self, Aggregate};
use crate::document::{key_entries, present, Data, KeyKind};
use crate::metadata::{
    composite_sub_fields, FieldMetadata, FieldType, ObjectMetadata, RelationType, WorkspaceMetadata,
};
use crate::Unsupported;

type Sel = SelectionSet<'static, String>;
type Fld = Field<'static, String>;

/// What to put in the answer for one connection (`people`, `companies`).
#[derive(Debug, Clone, PartialEq)]
pub struct ConnectionPlan {
    pub items: Vec<ConnItem>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum ConnItem {
    Typename {
        key: String,
        value: String,
    },
    TotalCount {
        key: String,
    },
    /// `countNotEmptyAddress`, `minCreatedAt`, ... (`crate::aggregate`).
    Aggregate {
        key: String,
        aggregate: Aggregate,
    },
    /// A name the reference's schema does not have, which it answers `null`
    /// (`crate::aggregate::in_reference_schema`).
    Null {
        key: String,
    },
    Edges {
        key: String,
        items: Vec<EdgeItem>,
    },
    PageInfo {
        key: String,
        items: Vec<PageInfoItem>,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub enum EdgeItem {
    Typename { key: String, value: String },
    Cursor { key: String },
    Node { key: String, plan: NodePlan },
}

#[derive(Debug, Clone, PartialEq)]
pub enum PageInfoItem {
    Typename { key: String },
    HasNextPage { key: String },
    HasPreviousPage { key: String },
    StartCursor { key: String },
    EndCursor { key: String },
}

/// One record, as selected.
#[derive(Debug, Clone, PartialEq)]
pub struct NodePlan {
    pub object_id: Uuid,
    pub items: Vec<NodeItem>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum NodeItem {
    Typename {
        key: String,
        value: String,
    },
    /// A field shown as `present` shows it (a scalar, a join column's id).
    Value {
        key: String,
        stored_key: String,
    },
    /// A composite field, the parts selected.
    Composite {
        key: String,
        stored_key: String,
        typename: &'static str,
        parts: Vec<PartItem>,
    },
    /// A files field selected with its parts (`avatarFile { fileId ... }`).
    Files {
        key: String,
        stored_key: String,
    },
    /// A many-to-one relation: the target record, loaded by the id held under
    /// `join_key`.
    Relation {
        key: String,
        join_key: String,
        target: Box<NodePlan>,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub enum PartItem {
    Typename {
        key: String,
        value: &'static str,
    },
    Part {
        name: String,
        nested: Option<NestedPlan>,
    },
}

/// The selection under a part that holds JSON objects (`context`,
/// `secondaryLinks`, `additionalPhones`).
#[derive(Debug, Clone, PartialEq)]
pub struct NestedPlan {
    pub items: Vec<NestedItem>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum NestedItem {
    Typename { key: String, value: &'static str },
    Field { name: String },
}

impl NodePlan {
    /// The many-to-one relations to load: the key that holds the id, and the
    /// target object.
    pub fn relations(&self) -> Vec<(&str, Uuid)> {
        self.items
            .iter()
            .filter_map(|item| match item {
                NodeItem::Relation {
                    join_key, target, ..
                } => Some((join_key.as_str(), target.object_id)),
                _ => None,
            })
            .collect()
    }
}

impl ConnectionPlan {
    /// The record plan, when the edges' nodes are selected.
    pub fn node_plan(&self) -> Option<&NodePlan> {
        self.items.iter().find_map(|item| match item {
            ConnItem::Edges { items, .. } => items.iter().find_map(|edge| match edge {
                EdgeItem::Node { plan, .. } => Some(plan),
                _ => None,
            }),
            _ => None,
        })
    }

    /// The aggregate fields of the selection, by response key.
    pub fn aggregates(&self) -> Vec<(&str, &Aggregate)> {
        self.items
            .iter()
            .filter_map(|item| match item {
                ConnItem::Aggregate { key, aggregate } => Some((key.as_str(), aggregate)),
                _ => None,
            })
            .collect()
    }

    pub fn wants_total_count(&self) -> bool {
        self.items
            .iter()
            .any(|item| matches!(item, ConnItem::TotalCount { .. }))
    }

    /// True when the answer needs the page's rows: edges or page info.
    pub fn wants_rows(&self) -> bool {
        self.items
            .iter()
            .any(|item| matches!(item, ConnItem::Edges { .. } | ConnItem::PageInfo { .. }))
    }
}

fn pascal(name_singular: &str) -> String {
    let mut chars = name_singular.chars();
    match chars.next() {
        Some(first) => format!("{}{}", first.to_uppercase(), chars.as_str()),
        None => String::new(),
    }
}

fn composite_typename(field_type: &FieldType) -> Option<&'static str> {
    Some(match field_type {
        FieldType::Actor => "Actor",
        FieldType::Address => "Address",
        FieldType::Currency => "Currency",
        FieldType::Emails => "Emails",
        FieldType::FullName => "FullName",
        FieldType::Links => "Links",
        FieldType::Phones => "Phones",
        FieldType::RichText => "RichText",
        _ => return None,
    })
}

/// The selection of a leaf-less field: what is allowed below a plain field
/// (`field.selection_set` empty).
fn has_selection(field: &Fld) -> bool {
    !field.selection_set.items.is_empty()
}

/// The plain fields of a selection: no fragments, no alias, no directive, no
/// arguments - each refused by name.
fn plain_fields<'a>(selection: &'a Sel, context: &str) -> Result<Vec<&'a Fld>, Unsupported> {
    let mut out = Vec::with_capacity(selection.items.len());
    for item in &selection.items {
        let field = match item {
            Selection::Field(field) => field,
            Selection::FragmentSpread(spread) => {
                return Err(Unsupported::new(format!(
                    "the fragment spread `...{}` in the selection of {context}",
                    spread.fragment_name
                )))
            }
            Selection::InlineFragment(_) => {
                return Err(Unsupported::new(format!(
                    "an inline fragment in the selection of {context}"
                )))
            }
        };
        if let Some(alias) = &field.alias {
            return Err(Unsupported::new(format!(
                "the alias `{alias}` on `{}` in {context} (nested aliases collapse in the reference)",
                field.name
            )));
        }
        if !field.directives.is_empty() {
            return Err(Unsupported::new(format!(
                "a directive on `{}` in {context}",
                field.name
            )));
        }
        if !field.arguments.is_empty() {
            return Err(Unsupported::new(format!(
                "an argument on `{}` in {context}",
                field.name
            )));
        }
        out.push(field);
    }
    Ok(out)
}

/// The plan of one root field that is a connection.
pub fn plan_connection(
    workspace: &WorkspaceMetadata,
    object: &ObjectMetadata,
    selection: &Sel,
) -> Result<ConnectionPlan, Unsupported> {
    let typename = pascal(&object.name_singular);
    let context = format!("`{}`", object.name_plural);
    let mut items = Vec::new();
    let mut seen: Vec<&str> = Vec::new();
    for field in plain_fields(selection, &context)? {
        let name = field.name.as_str();
        if seen.contains(&name) {
            return Err(Unsupported::new(format!(
                "`{name}` selected twice in {context}"
            )));
        }
        seen.push(name);
        let key = field.name.clone();
        match name {
            "__typename" => items.push(ConnItem::Typename {
                key,
                value: format!("{typename}Connection"),
            }),
            "totalCount" => {
                no_selection(field, &context)?;
                items.push(ConnItem::TotalCount { key });
            }
            "edges" => {
                let mut edge_items = Vec::new();
                let mut edge_seen: Vec<&str> = Vec::new();
                for edge in plain_fields(&field.selection_set, "`edges`")? {
                    let edge_name = edge.name.as_str();
                    if edge_seen.contains(&edge_name) {
                        return Err(Unsupported::new(format!(
                            "`{edge_name}` selected twice in `edges`"
                        )));
                    }
                    edge_seen.push(edge_name);
                    let edge_key = edge.name.clone();
                    match edge_name {
                        "__typename" => edge_items.push(EdgeItem::Typename {
                            key: edge_key,
                            value: format!("{typename}Edge"),
                        }),
                        "cursor" => {
                            no_selection(edge, "`edges`")?;
                            edge_items.push(EdgeItem::Cursor { key: edge_key });
                        }
                        "node" => {
                            let plan = plan_node(workspace, object, &edge.selection_set, 0)?;
                            edge_items.push(EdgeItem::Node {
                                key: edge_key,
                                plan,
                            });
                        }
                        other => {
                            return Err(Unsupported::new(format!(
                                "the field `{other}` of `edges` in {context}"
                            )))
                        }
                    }
                }
                if !edge_items
                    .iter()
                    .any(|item| matches!(item, EdgeItem::Node { .. }))
                {
                    // seen on the reference: INTERNAL_SERVER_ERROR, "Cannot read
                    // properties of undefined (reading 'id')"
                    return Err(Unsupported::new(format!(
                        "`edges` selected without `node` in {context} (the reference fails on it)"
                    )));
                }
                items.push(ConnItem::Edges {
                    key,
                    items: edge_items,
                });
            }
            "pageInfo" => {
                let mut info = Vec::new();
                for entry in plain_fields(&field.selection_set, "`pageInfo`")? {
                    let entry_key = entry.name.clone();
                    no_selection(entry, "`pageInfo`")?;
                    info.push(match entry.name.as_str() {
                        "__typename" => PageInfoItem::Typename { key: entry_key },
                        "hasNextPage" => PageInfoItem::HasNextPage { key: entry_key },
                        "hasPreviousPage" => PageInfoItem::HasPreviousPage { key: entry_key },
                        "startCursor" => PageInfoItem::StartCursor { key: entry_key },
                        "endCursor" => PageInfoItem::EndCursor { key: entry_key },
                        other => {
                            return Err(Unsupported::new(format!(
                                "the field `{other}` of `pageInfo` in {context}"
                            )))
                        }
                    });
                }
                items.push(ConnItem::PageInfo { key, items: info });
            }
            other => {
                // an aggregate field, `null` for a name the reference does not
                // know, or a refusal that names it
                match aggregate::parse(object, other) {
                    Ok(aggregate) => {
                        no_selection(field, &context)?;
                        items.push(ConnItem::Aggregate { key, aggregate });
                    }
                    Err(refusal) => {
                        if aggregate::in_reference_schema(object, other) {
                            return Err(refusal);
                        }
                        no_selection(field, &context)?;
                        items.push(ConnItem::Null { key });
                    }
                }
            }
        }
    }
    Ok(ConnectionPlan { items })
}

fn no_selection(field: &Fld, context: &str) -> Result<(), Unsupported> {
    if has_selection(field) {
        Err(Unsupported::new(format!(
            "a selection below `{}` in {context}",
            field.name
        )))
    } else {
        Ok(())
    }
}

/// The plan of a record: the `node` of an edge, a find-one's selection, or the
/// target of a relation (`depth` 1).
pub fn plan_node(
    workspace: &WorkspaceMetadata,
    object: &ObjectMetadata,
    selection: &Sel,
    depth: usize,
) -> Result<NodePlan, Unsupported> {
    let context = format!("`{}`", object.name_singular);
    let entries = key_entries(object);
    let mut items = Vec::new();
    let mut seen: Vec<&str> = Vec::new();
    for field in plain_fields(selection, &context)? {
        let name = field.name.as_str();
        if seen.contains(&name) {
            return Err(Unsupported::new(format!(
                "`{name}` selected twice in {context}"
            )));
        }
        seen.push(name);
        let key = field.name.clone();
        if name == "__typename" {
            no_selection(field, &context)?;
            items.push(NodeItem::Typename {
                key,
                value: pascal(&object.name_singular),
            });
            continue;
        }
        // A stored key: a field's own name, or a join column.
        let entry = entries.iter().find(|entry| match entry.kind {
            KeyKind::Join => entry.key == name,
            _ => entry.field.name == name,
        });
        if let Some(entry) = entry {
            if !entry.field.is_active {
                return Err(Unsupported::new(format!(
                    "`{name}` of {context}: the field is not active"
                )));
            }
            match entry.kind {
                KeyKind::Join | KeyKind::Scalar => {
                    if entry.field.field_type == FieldType::Files && has_selection(field) {
                        files_selection(field, &context)?;
                        items.push(NodeItem::Files {
                            key,
                            stored_key: entry.key.clone(),
                        });
                    } else {
                        no_selection(field, &context)?;
                        items.push(NodeItem::Value {
                            key,
                            stored_key: entry.key.clone(),
                        });
                    }
                }
                KeyKind::Composite => {
                    let typename =
                        composite_typename(&entry.field.field_type).ok_or_else(|| {
                            Unsupported::new(format!(
                                "`{name}` of {context}: a composite of an unknown type"
                            ))
                        })?;
                    if !has_selection(field) {
                        return Err(Unsupported::new(format!(
                            "`{name}` of {context} is a composite field selected without its parts"
                        )));
                    }
                    let parts = plan_parts(&entry.field.field_type, name, field, typename)?;
                    items.push(NodeItem::Composite {
                        key,
                        stored_key: entry.key.clone(),
                        typename,
                        parts,
                    });
                }
            }
            continue;
        }
        // Not a stored key: a relation, or nothing.
        let Some(field_meta) = object.field_by_name(name) else {
            return Err(Unsupported::new(format!(
                "`{name}` is not a field of {context}"
            )));
        };
        if !field_meta.field_type.is_relation() {
            return Err(Unsupported::new(format!(
                "`{name}` of {context}: a field of type {} is not served",
                field_meta.field_type.as_upstream()
            )));
        }
        items.push(plan_relation(
            workspace, object, field_meta, field, &context, depth,
        )?);
    }
    Ok(NodePlan {
        object_id: object.id,
        items,
    })
}

fn files_selection(field: &Fld, context: &str) -> Result<(), Unsupported> {
    for part in plain_fields(
        &field.selection_set,
        &format!("`{}` of {context}", field.name),
    )? {
        if !matches!(
            part.name.as_str(),
            "fileId" | "label" | "extension" | "url" | "__typename"
        ) {
            return Err(Unsupported::new(format!(
                "the part `{}` of the files field `{}`",
                part.name, field.name
            )));
        }
    }
    Ok(())
}

fn plan_relation(
    workspace: &WorkspaceMetadata,
    object: &ObjectMetadata,
    field_meta: &FieldMetadata,
    field: &Fld,
    context: &str,
    depth: usize,
) -> Result<NodeItem, Unsupported> {
    let name = field_meta.name.as_str();
    let many_to_one = field_meta.field_type == FieldType::Relation
        && !field_meta.is_morph_head()
        && matches!(
            &field_meta.relation,
            Some(relation) if relation.relation_type == Some(RelationType::ManyToOne)
        );
    if !many_to_one {
        return Err(Unsupported::new(format!(
            "`{name}` of {context}: a to-many or morph relation (the reference gives its rows in no stated order)"
        )));
    }
    if depth >= 1 {
        return Err(Unsupported::new(format!(
            "`{name}` of {context}: a relation inside a relation"
        )));
    }
    if !has_selection(field) {
        return Err(Unsupported::new(format!(
            "the relation `{name}` of {context} selected without fields"
        )));
    }
    let target = field_meta
        .relation
        .as_ref()
        .and_then(|relation| relation.target_object_id)
        .and_then(|id| workspace.object_by_id(id))
        .ok_or_else(|| {
            Unsupported::new(format!(
                "`{name}` of {context}: the target object is not known"
            ))
        })?;
    let join_key = crate::metadata::join_column_name(name);
    if !key_entries(object)
        .iter()
        .any(|entry| entry.key == join_key)
    {
        return Err(Unsupported::new(format!(
            "`{name}` of {context}: no join column `{join_key}` is stored"
        )));
    }
    let plan = plan_node(workspace, target, &field.selection_set, depth + 1)?;
    Ok(NodeItem::Relation {
        key: field.name.clone(),
        join_key,
        target: Box::new(plan),
    })
}

/// The sub-fields a JSON-object part allows, and the name GraphQL gives the
/// object: the declared type of the part in the reference's schema
/// (introspection: `Links.secondaryLinks: [SecondaryLink!]`,
/// `Phones.additionalPhones: [AdditionalPhone!]`; asked live for
/// `Actor.context`, whose `__typename` is `ActorContext`).
fn nested_fields(
    field_type: &FieldType,
    part: &str,
) -> Option<(&'static [&'static str], &'static str)> {
    match (field_type, part) {
        (FieldType::Actor, "context") => {
            Some((&["provider", "applicationId", "workflowId"], "ActorContext"))
        }
        (_, "secondaryLinks") => Some((&["label", "url"], "SecondaryLink")),
        (_, "additionalPhones") => {
            Some((&["number", "callingCode", "countryCode"], "AdditionalPhone"))
        }
        _ => None,
    }
}

fn plan_parts(
    field_type: &FieldType,
    field_name: &str,
    field: &Fld,
    typename: &'static str,
) -> Result<Vec<PartItem>, Unsupported> {
    let context = format!("`{field_name}`");
    let sub_fields = composite_sub_fields(field_type);
    let mut parts = Vec::new();
    let mut seen: Vec<&str> = Vec::new();
    for part in plain_fields(&field.selection_set, &context)? {
        let name = part.name.as_str();
        if seen.contains(&name) {
            return Err(Unsupported::new(format!(
                "`{name}` selected twice in {context}"
            )));
        }
        seen.push(name);
        if name == "__typename" {
            no_selection(part, &context)?;
            parts.push(PartItem::Typename {
                key: part.name.clone(),
                value: typename,
            });
            continue;
        }
        let Some(sub) = sub_fields.iter().find(|sub| sub.name == name) else {
            return Err(Unsupported::new(format!(
                "`{name}` is not a part of {context}"
            )));
        };
        let nested = nested_fields(field_type, sub.name);
        match (has_selection(part), nested) {
            (false, None) => parts.push(PartItem::Part {
                name: sub.name.to_string(),
                nested: None,
            }),
            (true, Some((allowed, typename))) => {
                let mut items = Vec::new();
                for inner in plain_fields(&part.selection_set, &format!("`{field_name}.{name}`"))? {
                    no_selection(inner, &format!("`{field_name}.{name}`"))?;
                    if inner.name == "__typename" {
                        items.push(NestedItem::Typename {
                            key: inner.name.clone(),
                            value: typename,
                        });
                    } else if allowed.contains(&inner.name.as_str()) {
                        items.push(NestedItem::Field {
                            name: inner.name.clone(),
                        });
                    } else {
                        return Err(Unsupported::new(format!(
                            "`{}` is not a field of `{field_name}.{name}`",
                            inner.name
                        )));
                    }
                }
                parts.push(PartItem::Part {
                    name: sub.name.to_string(),
                    nested: Some(NestedPlan { items }),
                });
            }
            (true, None) => {
                return Err(Unsupported::new(format!(
                    "a selection below `{field_name}.{name}`, which holds no objects"
                )))
            }
            (false, Some(_)) => {
                return Err(Unsupported::new(format!(
                    "`{field_name}.{name}` selected without its fields"
                )))
            }
        }
    }
    Ok(parts)
}

/// The records loaded for the relations of a page: by target object, by id.
#[derive(Debug, Default)]
pub struct Related {
    by_object: HashMap<Uuid, HashMap<String, Data>>,
}

impl Related {
    pub fn new() -> Self {
        Related::default()
    }

    pub fn insert(&mut self, object: Uuid, id: String, data: Data) {
        self.by_object.entry(object).or_default().insert(id, data);
    }

    fn get(&self, object: Uuid, id: &str) -> Option<&Data> {
        self.by_object.get(&object)?.get(id)
    }
}

/// One row of a page.
#[derive(Debug, Clone)]
pub struct PageRow {
    pub stored: Data,
    pub cursor: String,
}

/// What the executor learned that the answer needs.
#[derive(Debug, Clone)]
pub struct PageData {
    pub rows: Vec<PageRow>,
    pub total_count: Option<u64>,
    /// The value of each aggregate field, by response key (`null` for none).
    pub aggregates: HashMap<String, Value>,
    pub has_next_page: bool,
    /// `hasPreviousPage`: true only when an `after` cursor was given; cursors
    /// are not served, so it is false.
    pub has_previous_page: bool,
}

/// The ids of the target records a page needs: per (join key, target object),
/// the distinct ids held by the rows, in order of first appearance.
pub fn relation_ids(plan: &NodePlan, rows: &[&Data]) -> Vec<(Uuid, Vec<String>)> {
    let mut out: Vec<(Uuid, Vec<String>)> = Vec::new();
    for (join_key, target) in plan.relations() {
        let mut ids: Vec<String> = Vec::new();
        for row in rows {
            if let Some(Value::String(id)) = row.get(join_key) {
                if !ids.contains(id) {
                    ids.push(id.clone());
                }
            }
        }
        match out.iter_mut().find(|(object, _)| *object == target) {
            Some((_, existing)) => {
                for id in ids {
                    if !existing.contains(&id) {
                        existing.push(id);
                    }
                }
            }
            None => out.push((target, ids)),
        }
    }
    out
}

/// The answer for one connection.
pub fn shape_connection(
    workspace: &WorkspaceMetadata,
    plan: &ConnectionPlan,
    page: &PageData,
    related: &Related,
) -> Result<Value, Unsupported> {
    let mut out = Map::new();
    for item in &plan.items {
        match item {
            ConnItem::Typename { key, value } => {
                out.insert(key.clone(), Value::String(value.clone()));
            }
            ConnItem::TotalCount { key } => {
                let total = page
                    .total_count
                    .ok_or_else(|| Unsupported::new("totalCount was asked for and not counted"))?;
                out.insert(key.clone(), Value::Number(total.into()));
            }
            ConnItem::Null { key } => {
                out.insert(key.clone(), Value::Null);
            }
            ConnItem::Aggregate { key, .. } => {
                let value = page.aggregates.get(key).ok_or_else(|| {
                    Unsupported::new(format!(
                        "the aggregate `{key}` was asked for and not computed"
                    ))
                })?;
                out.insert(key.clone(), value.clone());
            }
            ConnItem::Edges { key, items } => {
                let mut edges = Vec::with_capacity(page.rows.len());
                for row in &page.rows {
                    let mut edge = Map::new();
                    for item in items {
                        match item {
                            EdgeItem::Typename { key, value } => {
                                edge.insert(key.clone(), Value::String(value.clone()));
                            }
                            EdgeItem::Cursor { key } => {
                                edge.insert(key.clone(), Value::String(row.cursor.clone()));
                            }
                            EdgeItem::Node { key, plan } => {
                                edge.insert(
                                    key.clone(),
                                    shape_node(workspace, plan, &row.stored, related)?,
                                );
                            }
                        }
                    }
                    edges.push(Value::Object(edge));
                }
                out.insert(key.clone(), Value::Array(edges));
            }
            ConnItem::PageInfo { key, items } => {
                let mut info = Map::new();
                for item in items {
                    match item {
                        PageInfoItem::Typename { key } => {
                            info.insert(key.clone(), Value::String("PageInfo".into()));
                        }
                        PageInfoItem::HasNextPage { key } => {
                            info.insert(key.clone(), Value::Bool(page.has_next_page));
                        }
                        PageInfoItem::HasPreviousPage { key } => {
                            info.insert(key.clone(), Value::Bool(page.has_previous_page));
                        }
                        PageInfoItem::StartCursor { key } => {
                            info.insert(
                                key.clone(),
                                page.rows
                                    .first()
                                    .map_or(Value::Null, |row| Value::String(row.cursor.clone())),
                            );
                        }
                        PageInfoItem::EndCursor { key } => {
                            info.insert(
                                key.clone(),
                                page.rows
                                    .last()
                                    .map_or(Value::Null, |row| Value::String(row.cursor.clone())),
                            );
                        }
                    }
                }
                out.insert(key.clone(), Value::Object(info));
            }
        }
    }
    Ok(Value::Object(out))
}

/// One record, shaped as selected.
pub fn shape_node(
    workspace: &WorkspaceMetadata,
    plan: &NodePlan,
    stored: &Data,
    related: &Related,
) -> Result<Value, Unsupported> {
    let object = workspace
        .object_by_id(plan.object_id)
        .ok_or_else(|| Unsupported::new("the object of the selection is not known"))?;
    let shown = present(object, stored);
    let mut out = Map::new();
    for item in &plan.items {
        match item {
            NodeItem::Typename { key, value } => {
                out.insert(key.clone(), Value::String(value.clone()));
            }
            NodeItem::Value { key, stored_key } => {
                out.insert(
                    key.clone(),
                    shown.get(stored_key).cloned().unwrap_or(Value::Null),
                );
            }
            NodeItem::Files { key, stored_key } => {
                match shown.get(stored_key) {
                    None | Some(Value::Null) => {
                        out.insert(key.clone(), Value::Null);
                    }
                    Some(_) => {
                        return Err(Unsupported::new(format!(
                            "the files field `{key}` holds a value: its url is signed per call and is not made here"
                        )))
                    }
                }
            }
            NodeItem::Composite {
                key,
                stored_key,
                parts,
                ..
            } => {
                let value = shown.get(stored_key).cloned().unwrap_or(Value::Null);
                out.insert(key.clone(), shape_composite(key, parts, &value)?);
            }
            NodeItem::Relation {
                key,
                join_key,
                target,
            } => {
                let id = match stored.get(join_key) {
                    Some(Value::String(id)) => Some(id.as_str()),
                    _ => None,
                };
                let value = match id.and_then(|id| related.get(target.object_id, id)) {
                    Some(data) => shape_node(workspace, target, data, related)?,
                    None => Value::Null,
                };
                out.insert(key.clone(), value);
            }
        }
    }
    Ok(Value::Object(out))
}

fn shape_composite(field: &str, parts: &[PartItem], value: &Value) -> Result<Value, Unsupported> {
    let object = value.as_object();
    let mut out = Map::new();
    for part in parts {
        match part {
            PartItem::Typename { key, value } => {
                out.insert(key.clone(), Value::String((*value).to_string()));
            }
            PartItem::Part { name, nested } => {
                let part_value = object
                    .and_then(|object| object.get(name))
                    .cloned()
                    .unwrap_or(Value::Null);
                let shaped = match nested {
                    None => part_value,
                    Some(plan) => shape_nested(&format!("{field}.{name}"), plan, &part_value)?,
                };
                out.insert(name.clone(), shaped);
            }
        }
    }
    Ok(Value::Object(out))
}

/// The objects under `context`, `secondaryLinks`, `additionalPhones`: the
/// selected keys of each, a missing one as null, `__typename` the declared
/// type's name.
fn shape_nested(path: &str, plan: &NestedPlan, value: &Value) -> Result<Value, Unsupported> {
    let one = |object: &Map<String, Value>| -> Result<Value, Unsupported> {
        let mut out = Map::new();
        for item in &plan.items {
            match item {
                NestedItem::Typename { key, value } => {
                    out.insert(key.clone(), Value::String((*value).to_string()));
                }
                NestedItem::Field { name } => {
                    out.insert(
                        name.clone(),
                        object.get(name).cloned().unwrap_or(Value::Null),
                    );
                }
            }
        }
        Ok(Value::Object(out))
    };
    match value {
        Value::Null => Ok(Value::Null),
        Value::Object(object) => one(object),
        Value::Array(items) => {
            let mut out = Vec::with_capacity(items.len());
            for item in items {
                match item {
                    Value::Object(object) => out.push(one(object)?),
                    _ => {
                        return Err(Unsupported::new(format!(
                            "`{path}` holds an item that is not an object"
                        )))
                    }
                }
            }
            Ok(Value::Array(out))
        }
        _ => Err(Unsupported::new(format!(
            "`{path}` holds a value that is not an object or list"
        ))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::classify::parse;
    use crate::test_support::{workspace, COMPANY_ID, PERSON_ID};
    use graphql_parser::query::{Definition, OperationDefinition};
    use serde_json::json;

    fn root_selection(query: &str) -> Sel {
        let document = parse(query).unwrap();
        let Definition::Operation(operation) = &document.definitions[0] else {
            panic!("an operation");
        };
        let set = match operation {
            OperationDefinition::SelectionSet(set) => set,
            OperationDefinition::Query(query) => &query.selection_set,
            _ => panic!("a query"),
        };
        let Selection::Field(field) = &set.items[0] else {
            panic!("a field");
        };
        field.selection_set.clone()
    }

    fn plan(query: &str) -> Result<ConnectionPlan, Unsupported> {
        let ws = workspace();
        let person = ws.object_by_id(Uuid::from_u128(PERSON_ID)).unwrap();
        plan_connection(&ws, person, &root_selection(query))
    }

    fn data(value: Value) -> Data {
        value.as_object().unwrap().clone()
    }

    #[test]
    fn totalcount_only_needs_no_rows() {
        let p = plan("{ people { totalCount __typename } }").unwrap();
        assert!(p.wants_total_count());
        assert!(!p.wants_rows());
        assert!(p.node_plan().is_none());
    }

    #[test]
    fn what_is_not_served_is_refused_by_name() {
        for (query, needle) in [
            (
                "{ people { countUniqueValuesName } }",
                "countUniqueValuesName",
            ),
            ("{ people { edges { node { nope } } } }", "nope"),
            (
                "{ people { edges { node { company { people { edges { node { id } } } } } } } }",
                "to-many",
            ),
            ("{ people { edges { x: node { id } } } }", "alias"),
            (
                "{ people { edges { node { id @skip(if: true) } } } }",
                "directive",
            ),
            (
                "{ people { edges { node { ...F } } } } fragment F on Person { id }",
                "fragment",
            ),
            (
                "{ people { edges { node { name } } } }",
                "without its parts",
            ),
            (
                "{ people { edges { node { name { middle } } } } }",
                "middle",
            ),
            (
                "{ people { edges { node { id { x } } } } }",
                "selection below",
            ),
            ("{ people { edges { node { id id } } } }", "twice"),
            ("{ people { edges { cursor } } }", "without `node`"),
            (
                "{ people { edges { node { company } } } }",
                "without fields",
            ),
        ] {
            let m = plan(query).expect_err(query).0;
            assert!(m.contains(needle), "{query}: {m}");
        }
        // a to-many relation of the company
        let ws = workspace();
        let company = ws.object_by_id(Uuid::from_u128(COMPANY_ID)).unwrap();
        let m = plan_connection(
            &ws,
            company,
            &root_selection(
                "{ companies { edges { node { people { edges { node { id } } } } } } }",
            ),
        )
        .unwrap_err()
        .0;
        assert!(m.contains("people") && m.contains("to-many"), "{m}");
    }

    #[test]
    fn the_answer_follows_the_selection_in_its_order() {
        let ws = workspace();
        let query = "{ people { pageInfo { endCursor hasNextPage __typename } edges { cursor node { jobTitle __typename id name { lastName firstName __typename } companyId company { __typename name id } avatarFile { fileId url } createdBy { source context { provider __typename2: provider } } } __typename } totalCount } }";
        // `createdBy.context` with an alias is refused; take it out
        assert!(plan(query).is_err());
        let query = "{ people { pageInfo { endCursor hasNextPage __typename } edges { cursor node { jobTitle __typename id name { lastName firstName __typename } companyId company { __typename name id } avatarFile { fileId url } createdBy { source name context { provider applicationId } __typename } } __typename } totalCount } }";
        let p = plan(query).unwrap();
        let stored = data(json!({
            "id": "a", "name": {"firstName": "Ada", "lastName": null}, "jobTitle": null,
            "companyId": "c1", "avatarFile": null,
            "createdBy": {"source": "IMPORT", "name": null, "workspaceMemberId": null, "context": null}
        }));
        let mut related = Related::new();
        related.insert(
            Uuid::from_u128(COMPANY_ID),
            "c1".into(),
            data(json!({"id": "c1", "name": "Acme", "domainName": null})),
        );
        let page = PageData {
            rows: vec![PageRow {
                stored,
                cursor: "cur".into(),
            }],
            total_count: Some(1200),
            aggregates: Default::default(),
            has_next_page: true,
            has_previous_page: false,
        };
        let shaped = shape_connection(&ws, &p, &page, &related).unwrap();
        let text = shaped.to_string();
        assert_eq!(
            text,
            r#"{"pageInfo":{"endCursor":"cur","hasNextPage":true,"__typename":"PageInfo"},"edges":[{"cursor":"cur","node":{"jobTitle":"","__typename":"Person","id":"a","name":{"lastName":"","firstName":"Ada","__typename":"FullName"},"companyId":"c1","company":{"__typename":"Company","name":"Acme","id":"c1"},"avatarFile":null,"createdBy":{"source":"IMPORT","name":"","context":null,"__typename":"Actor"}},"__typename":"PersonEdge"}],"totalCount":1200}"#
        );
    }

    #[test]
    fn a_missing_relation_target_and_an_empty_page() {
        let ws = workspace();
        let p = plan(
            "{ people { edges { node { company { id } } } pageInfo { startCursor endCursor } } }",
        )
        .unwrap();
        let page = PageData {
            rows: vec![PageRow {
                stored: data(json!({"id": "a", "companyId": null})),
                cursor: "x".into(),
            }],
            total_count: None,
            aggregates: Default::default(),
            has_next_page: false,
            has_previous_page: false,
        };
        let shaped = shape_connection(&ws, &p, &page, &Related::new()).unwrap();
        assert_eq!(shaped["edges"][0]["node"]["company"], Value::Null);
        let empty = PageData {
            rows: vec![],
            total_count: None,
            aggregates: Default::default(),
            has_next_page: false,
            has_previous_page: false,
        };
        let shaped = shape_connection(&ws, &p, &empty, &Related::new()).unwrap();
        assert_eq!(shaped["edges"], json!([]));
        assert_eq!(
            shaped["pageInfo"],
            json!({"startCursor": null, "endCursor": null})
        );
    }

    #[test]
    fn a_files_value_is_refused_at_shaping_and_a_typename_below_a_json_part_is_shaped() {
        let ws = workspace();
        let p = plan("{ people { edges { node { avatarFile { fileId } } } } }").unwrap();
        let page = PageData {
            rows: vec![PageRow {
                stored: data(json!({"id": "a", "avatarFile": [{"fileId": "f"}]})),
                cursor: "x".into(),
            }],
            total_count: None,
            aggregates: Default::default(),
            has_next_page: false,
            has_previous_page: false,
        };
        let m = shape_connection(&ws, &p, &page, &Related::new())
            .unwrap_err()
            .0;
        assert!(m.contains("avatarFile") && m.contains("signed"), "{m}");

        let p =
            plan("{ people { edges { node { createdBy { context { provider __typename } } } } } }")
                .unwrap();
        let page = PageData {
            rows: vec![PageRow {
                stored: data(json!({"id": "a", "createdBy": {"context": {"provider": "x"}}})),
                cursor: "x".into(),
            }],
            total_count: None,
            aggregates: Default::default(),
            has_next_page: false,
            has_previous_page: false,
        };
        // the declared type's name, asked of the reference for an Actor's context
        let shaped = shape_connection(&ws, &p, &page, &Related::new()).unwrap();
        assert_eq!(
            shaped["edges"][0]["node"]["createdBy"]["context"],
            json!({"provider": "x", "__typename": "ActorContext"})
        );
    }

    #[test]
    fn relation_ids_are_distinct_and_in_order() {
        let p = plan("{ people { edges { node { company { id } } } } }").unwrap();
        let node = p.node_plan().unwrap();
        let rows = [
            data(json!({"companyId": "b"})),
            data(json!({"companyId": "a"})),
            data(json!({"companyId": "b"})),
            data(json!({"companyId": null})),
        ];
        let refs: Vec<&Data> = rows.iter().collect();
        let ids = relation_ids(node, &refs);
        assert_eq!(
            ids,
            vec![(
                Uuid::from_u128(COMPANY_ID),
                vec!["b".to_string(), "a".to_string()]
            )]
        );
    }
}
