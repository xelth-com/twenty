//! A selection set -> the plan of what to read (the keys to show, the
//! many-to-one relations to load) and the shaping of stored documents into
//! the answer, in the order selected.
//!
//! The reference's answer follows the selection: keys in the order asked,
//! nested aliases collapsing onto the field name (so an alias below the root
//! is refused here, not guessed), a missing value as `null`, `__typename`
//! wherever asked. Plain fields and composites go through
//! [`crate::document::present`]. A many-to-one relation is a record of the
//! target object, loaded by its id by the caller. A one-to-many relation is a
//! connection inside the record, read from the target object's table by its
//! join column ([`crate::relation`]); it is answered only where the reference's
//! answer does not depend on an order it does not state.

use std::collections::HashMap;

use graphql_parser::query::{Field, Selection, SelectionSet};
use serde_json::{Map, Value};
use uuid::Uuid;

use crate::aggregate::{self, Aggregate};
use crate::document::{key_entries, present, Data, KeyKind};
use crate::metadata::{
    composite_sub_fields, FieldMetadata, FieldType, ObjectMetadata, RelationType, WorkspaceMetadata,
};
use crate::relation::{is_to_many_field, to_many_link, Children};
use crate::{Rejection, Unsupported};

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
    Typename {
        key: String,
    },
    HasNextPage {
        key: String,
    },
    HasPreviousPage {
        key: String,
    },
    StartCursor {
        key: String,
    },
    EndCursor {
        key: String,
    },
    /// A name `pageInfo` does not have: `null` (a group-by only, `validate.sel.pageInfo.unknown`).
    Null {
        key: String,
    },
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
        /// True when the selection of the target names `deletedAt`. The
        /// reference assigns a to-one target as a copy made before the
        /// relations below it are loaded, except when `deletedAt` is
        /// selected: only then are the relations below it in the answer
        /// (see [`shape_node`]).
        shows_deleted: bool,
    },
    /// A one-to-many relation: a connection of the target's records.
    ToMany(Box<ToManyPlan>),
    /// A name the record does not have: `null` (a group-by only, `validate.sel.node.unknown`).
    Null {
        key: String,
    },
}

/// A one-to-many relation selected as a connection inside a record.
#[derive(Debug, Clone, PartialEq)]
pub struct ToManyPlan {
    /// The key in the answer (the field's name: aliases are refused).
    pub key: String,
    /// The field's name, in messages.
    pub field: String,
    /// The object whose records the connection holds.
    pub target: Uuid,
    /// The key of a target record that holds the parent's id.
    pub join_key: String,
    /// What is selected of the connection (`edges`, `totalCount`, ...).
    pub connection: ConnectionPlan,
    /// The relation's place in the selection, the response keys from the
    /// root joined with dots: what the records read for it are stored under.
    pub path: String,
}

/// Where a record sits in the selection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Place {
    /// The response keys of the relations above, joined with dots.
    pub path: String,
    /// True below a to-many relation: the reference refuses another to-many
    /// relation anywhere below one.
    pub below_to_many: bool,
    /// True in a group-by: a selected name the object does not have is `null`, as the reference answers (rule 2, decision 6); in a
    /// list it is a refusal by name.
    pub lenient: bool,
}

impl Place {
    /// The record of a find-one, or a node of a root find-many.
    pub fn root() -> Place {
        Place {
            path: String::new(),
            below_to_many: false,
            lenient: false,
        }
    }

    /// The place of the nodes of a group-by.
    pub fn lenient_root() -> Place {
        Place {
            lenient: true,
            ..Place::root()
        }
    }

    fn below(&self, key: &str, to_many: bool) -> Place {
        Place {
            path: if self.path.is_empty() {
                key.to_string()
            } else {
                format!("{}.{key}", self.path)
            },
            below_to_many: self.below_to_many || to_many,
            lenient: self.lenient,
        }
    }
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
    /// True when the record selects a relation of any kind.
    pub fn has_relations(&self) -> bool {
        self.items
            .iter()
            .any(|item| matches!(item, NodeItem::Relation { .. } | NodeItem::ToMany(_)))
    }

    /// The one-to-many relations of the record.
    pub fn to_many(&self) -> Vec<&ToManyPlan> {
        self.items
            .iter()
            .filter_map(|item| match item {
                NodeItem::ToMany(plan) => Some(plan.as_ref()),
                _ => None,
            })
            .collect()
    }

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
    plain_fields_taking(selection, context, &|_| false)
}

/// As [`plain_fields`], but a field for which `takes_arguments` is true may
/// carry arguments (a to-many relation: the reference ignores them).
fn plain_fields_taking<'a>(
    selection: &'a Sel,
    context: &str,
    takes_arguments: &dyn Fn(&str) -> bool,
) -> Result<Vec<&'a Fld>, Unsupported> {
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
        if !field.arguments.is_empty() && !takes_arguments(&field.name) {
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
    plan_connection_at(workspace, object, selection, &Place::root(), false)
}

/// The plan of one field of a group of a group-by: as [`plan_connection`], but a field its nodes or its `pageInfo` do not have is
/// `null`, as the reference answers (`edges { <unknown> }` is a recorded failure and stays refused).
pub fn plan_group_connection(
    workspace: &WorkspaceMetadata,
    object: &ObjectMetadata,
    selection: &Sel,
) -> Result<ConnectionPlan, Unsupported> {
    plan_connection_at(workspace, object, selection, &Place::lenient_root(), false)
}

/// The plan of a connection; `nested` for the connection of a to-many
/// relation inside a record, which has no aggregate fields (the reference
/// reads those per parent, over every related record: not served). Its nodes
/// are at `place`.
fn plan_connection_at(
    workspace: &WorkspaceMetadata,
    object: &ObjectMetadata,
    selection: &Sel,
    place: &Place,
    nested: bool,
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
                value: if place.lenient && !nested {
                    format!("{typename}GroupByConnection")
                } else {
                    format!("{typename}Connection")
                },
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
                            let plan = plan_node(workspace, object, &edge.selection_set, place)?;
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
                        _ if place.lenient => PageInfoItem::Null { key: entry_key },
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
                        if nested {
                            return Err(Unsupported::new(format!(
                                "the aggregate field `{other}` in the to-many relation {context}\
                 (the reference computes it per parent over every related record)"
                            )));
                        }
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
/// target of a relation; `place` says where it sits.
pub fn plan_node(
    workspace: &WorkspaceMetadata,
    object: &ObjectMetadata,
    selection: &Sel,
    place: &Place,
) -> Result<NodePlan, Unsupported> {
    let context = format!("`{}`", object.name_singular);
    let entries = key_entries(object);
    let mut items = Vec::new();
    let mut seen: Vec<&str> = Vec::new();
    // A to-many relation of the object may carry arguments: the reference
    // accepts and ignores every argument there.
    let takes_arguments = |name: &str| object.field_by_name(name).is_some_and(is_to_many_field);
    for field in plain_fields_taking(selection, &context, &takes_arguments)? {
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
            // a group-by answers `null` for a name the record does not have (a leaf: one with a selection is not recorded)
            if place.lenient && !has_selection(field) {
                items.push(NodeItem::Null { key });
                continue;
            }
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
            workspace, object, field_meta, field, &context, place,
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
    place: &Place,
) -> Result<NodeItem, Unsupported> {
    let name = field_meta.name.as_str();
    if is_to_many_field(field_meta) {
        return plan_to_many(workspace, object, field_meta, field, context, place);
    }
    // A to-one relation: a plain one, or a member of a morph relation (which
    // holds a join column like any other; the head holds none and is not a
    // field of the schema).
    let to_one = matches!(
        &field_meta.relation,
        Some(relation) if relation.relation_type == Some(RelationType::ManyToOne)
    ) && match field_meta.field_type {
        FieldType::Relation => true,
        FieldType::MorphRelation => !field_meta.is_morph_head(),
        _ => false,
    };
    if !to_one {
        return Err(Unsupported::new(format!(
            "`{name}` of {context}: a morph relation that is not a member's many-to-one (a head or a morph one-to-many)"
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
    let plan = plan_node(
        workspace,
        target,
        &field.selection_set,
        &place.below(&field.name, false),
    )?;
    let shows_deleted = plan.items.iter().any(
        |item| matches!(item, NodeItem::Value { stored_key, .. } if stored_key == "deletedAt"),
    );
    Ok(NodeItem::Relation {
        key: field.name.clone(),
        join_key,
        target: Box::new(plan),
        shows_deleted,
    })
}

/// A one-to-many relation selected as a connection.
fn plan_to_many(
    workspace: &WorkspaceMetadata,
    object: &ObjectMetadata,
    field_meta: &FieldMetadata,
    field: &Fld,
    context: &str,
    place: &Place,
) -> Result<NodeItem, Unsupported> {
    let name = field_meta.name.as_str();
    if place.below_to_many {
        return Err(Unsupported::new(format!(
            "`{name}` of {context}: a one-to-many relation below a one-to-many relation \
                 (the reference answers BAD_USER_INPUT: Query complexity is too high. One-to-Many \
                 relation cannot be nested in another One-to-Many relation.)"
        )));
    }
    if !has_selection(field) {
        return Err(Unsupported::new(format!(
            "the relation `{name}` of {context} selected without fields"
        )));
    }
    let link = to_many_link(workspace, object, field_meta)?;
    let target = workspace.object_by_id(link.target).ok_or_else(|| {
        Unsupported::new(format!(
            "`{name}` of {context}: the target object is not known"
        ))
    })?;
    let below = place.below(&field.name, true);
    let connection = plan_connection_at(workspace, target, &field.selection_set, &below, true)?;
    Ok(NodeItem::ToMany(Box::new(ToManyPlan {
        key: field.name.clone(),
        field: name.to_string(),
        target: link.target,
        join_key: link.join_key,
        connection,
        path: below.path,
    })))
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
        (_, "additionalPhones") => Some((
            &["number", "callingCode", "countryCode", "category"],
            "AdditionalPhone",
        )),
        (FieldType::RichText, "files") => {
            Some((&["fileId", "label", "extension", "url"], "FileObject"))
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

/// The records loaded for the relations of a page: by target object, by id
/// (the targets of to-one relations), and the records of each to-many
/// relation, by the relation's key in the answer.
#[derive(Debug, Default)]
pub struct Related {
    by_object: HashMap<Uuid, HashMap<String, Data>>,
    children: HashMap<String, Children>,
}

impl Related {
    pub fn new() -> Self {
        Related::default()
    }

    pub fn insert(&mut self, object: Uuid, id: String, data: Data) {
        self.by_object.entry(object).or_default().insert(id, data);
    }

    /// A loaded target record, by object and id.
    pub fn get(&self, object: Uuid, id: &str) -> Option<&Data> {
        self.by_object.get(&object)?.get(id)
    }

    /// What was read for the to-many relation selected under `key`.
    pub fn insert_children(&mut self, key: &str, children: Children) {
        self.children.insert(key.to_string(), children);
    }

    pub fn children(&self, key: &str) -> Option<&Children> {
        self.children.get(key)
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

/// The most relation hops below a root record: the reference answers a
/// record at depth 5 with `Maximum depth of 5 reached` (asked of it: a record
/// of a to-one chain four deep is answered, one five deep is the error).
pub const CONNECTION_MAX_DEPTH: usize = 5;

/// The reference's error for a record at [`CONNECTION_MAX_DEPTH`]: as it
/// answers it (root field `null`, this error beside it).
fn depth_error() -> Unsupported {
    Unsupported::rejected(
        format!(
            "a record at depth {CONNECTION_MAX_DEPTH} (the reference answers `Maximum depth of {CONNECTION_MAX_DEPTH} reached`)"
        ),
        Rejection {
            message: format!("Maximum depth of {CONNECTION_MAX_DEPTH} reached"),
            sub_code: "MAX_DEPTH_REACHED".into(),
            user_friendly_message: "An error occurred.".into(),
            code: "BAD_USER_INPUT".into(),
        },
    )
}

/// The answer for one connection of a root field.
pub fn shape_connection(
    workspace: &WorkspaceMetadata,
    plan: &ConnectionPlan,
    page: &PageData,
    related: &Related,
) -> Result<Value, Unsupported> {
    shape_connection_at(workspace, plan, page, related, 0)
}

/// The answer for a connection whose nodes are at `depth`.
fn shape_connection_at(
    workspace: &WorkspaceMetadata,
    plan: &ConnectionPlan,
    page: &PageData,
    related: &Related,
    depth: usize,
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
                                    shape_node_at(
                                        workspace,
                                        plan,
                                        &row.stored,
                                        related,
                                        depth,
                                        false,
                                    )?,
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
                        PageInfoItem::Null { key } => {
                            info.insert(key.clone(), Value::Null);
                        }
                    }
                }
                out.insert(key.clone(), Value::Object(info));
            }
        }
    }
    Ok(Value::Object(out))
}

/// One record of a root field, shaped as selected.
pub fn shape_node(
    workspace: &WorkspaceMetadata,
    plan: &NodePlan,
    stored: &Data,
    related: &Related,
) -> Result<Value, Unsupported> {
    shape_node_at(workspace, plan, stored, related, 0, false)
}

/// True when a loaded record is soft-deleted.
fn is_deleted(data: &Data) -> bool {
    data.get("deletedAt").is_some_and(|value| !value.is_null())
}

/// One record at `depth`, shaped as selected.
///
/// `copy` is true for the target of a to-one relation whose selection does
/// not name `deletedAt`. The reference assigns such a target as a copy made
/// *before* the relations below it are loaded, so the relations below it are
/// not in the answer: a to-one is `null`, a to-many an empty connection, and
/// a join column is what is stored. Where `deletedAt` is selected the record
/// itself is assigned and its relations are there (found on the reference:
/// `person { company { people { ... } } }` is empty, with `deletedAt` on the
/// company it is not; the record page always selects `deletedAt`).
///
/// A to-one target that is soft-deleted is `null`, and so is the join column
/// that points at it, wherever that column is selected in the record (found
/// on the reference: a timeline activity of a deleted `eckProbe` has
/// `targetEckProbeId: null`).
fn shape_node_at(
    workspace: &WorkspaceMetadata,
    plan: &NodePlan,
    stored: &Data,
    related: &Related,
    depth: usize,
    copy: bool,
) -> Result<Value, Unsupported> {
    if depth >= CONNECTION_MAX_DEPTH {
        return Err(depth_error());
    }
    let object = workspace
        .object_by_id(plan.object_id)
        .ok_or_else(|| Unsupported::new("the object of the selection is not known"))?;
    let shown = present(object, stored);
    // Join columns that point at a soft-deleted target read as null.
    let mut nulled: Vec<&str> = Vec::new();
    if !copy {
        for item in &plan.items {
            if let NodeItem::Relation {
                join_key, target, ..
            } = item
            {
                let id = match stored.get(join_key) {
                    Some(Value::String(id)) => Some(id.as_str()),
                    _ => None,
                };
                if id
                    .and_then(|id| related.get(target.object_id, id))
                    .is_some_and(is_deleted)
                {
                    nulled.push(join_key.as_str());
                }
            }
        }
    }
    let mut out = Map::new();
    for item in &plan.items {
        match item {
            NodeItem::Typename { key, value } => {
                out.insert(key.clone(), Value::String(value.clone()));
            }
            NodeItem::Null { key } => {
                out.insert(key.clone(), Value::Null);
            }
            NodeItem::Value { key, stored_key } => {
                let value = if nulled.contains(&stored_key.as_str()) {
                    Value::Null
                } else {
                    shown.get(stored_key).cloned().unwrap_or(Value::Null)
                };
                out.insert(key.clone(), value);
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
                shows_deleted,
            } => {
                let id = match stored.get(join_key) {
                    Some(Value::String(id)) => Some(id.as_str()),
                    _ => None,
                };
                let value = if copy {
                    // not in the copy the reference answers from
                    Value::Null
                } else {
                    match id.and_then(|id| related.get(target.object_id, id)) {
                        Some(data) if !is_deleted(data) => shape_node_at(
                            workspace,
                            target,
                            data,
                            related,
                            depth + 1,
                            !shows_deleted,
                        )?,
                        _ => Value::Null,
                    }
                };
                out.insert(key.clone(), value);
            }
            NodeItem::ToMany(plan) if copy => {
                // not in the copy: an empty connection
                let page = PageData {
                    rows: Vec::new(),
                    total_count: Some(0),
                    aggregates: HashMap::new(),
                    has_next_page: false,
                    has_previous_page: false,
                };
                out.insert(
                    plan.key.clone(),
                    shape_connection_at(workspace, &plan.connection, &page, related, depth + 1)?,
                );
            }
            NodeItem::ToMany(plan) => {
                let parent = match stored.get("id") {
                    Some(Value::String(id)) => id.as_str(),
                    _ => return Err(Unsupported::new("a record without an id")),
                };
                let children = related.children(&plan.path).ok_or_else(|| {
                    Unsupported::new(format!(
                        "the relation `{}` of `{}` was asked for and not loaded",
                        plan.field, object.name_singular
                    ))
                })?;
                let shows = plan.connection.wants_rows();
                if shows && !children.rows_read() {
                    return Err(Unsupported::new(format!(
                        "the records of `{}` were asked for and only counted",
                        plan.field
                    )));
                }
                let (count, rows) = children.decide(parent, shows).map_err(|why| {
                    Unsupported::new(why.describe(&plan.field, &object.name_singular))
                })?;
                let mut page_rows = Vec::with_capacity(rows.len());
                for row in rows {
                    let id = match row.get("id") {
                        Some(Value::String(id)) => id.as_str(),
                        _ => return Err(Unsupported::new("a related record without an id")),
                    };
                    page_rows.push(PageRow {
                        stored: row.clone(),
                        cursor: crate::cursor::encode_cursor(&[], id),
                    });
                }
                let page = PageData {
                    rows: page_rows,
                    total_count: Some(count),
                    aggregates: HashMap::new(),
                    has_next_page: false,
                    has_previous_page: false,
                };
                out.insert(
                    plan.key.clone(),
                    shape_connection_at(workspace, &plan.connection, &page, related, depth + 1)?,
                );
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
                if name == "files" && !part_value.is_null() {
                    return Err(Unsupported::new(format!(
                        "the files of `{field}.files` hold a value: their urls are signed per call and are not made here"
                    )));
                }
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

    fn company_plan(query: &str) -> Result<ConnectionPlan, Unsupported> {
        let ws = workspace();
        let company = ws.object_by_id(Uuid::from_u128(COMPANY_ID)).unwrap();
        plan_connection(&ws, company, &root_selection(query))
    }

    fn to_many_of(plan: &ConnectionPlan) -> &ToManyPlan {
        plan.node_plan().unwrap().to_many()[0]
    }

    #[test]
    fn a_to_many_relation_is_planned_with_its_target_and_join_key() {
        let plan = company_plan(
            "{ companies { edges { node { id people(first: 3, orderBy: [{position: DescNullsLast}]) { __typename totalCount pageInfo { hasNextPage } edges { __typename cursor node { id company { id } } } } } } } }",
        )
        .unwrap();
        let many = to_many_of(&plan);
        assert_eq!(many.key, "people");
        assert_eq!(many.target, Uuid::from_u128(PERSON_ID));
        assert_eq!(many.join_key, "companyId");
        assert_eq!(many.path, "people");
        assert!(many.connection.wants_total_count());
        assert!(many.connection.wants_rows());
        // the nodes are people, with their own to-one relation
        let node = many.connection.node_plan().unwrap();
        assert_eq!(node.object_id, Uuid::from_u128(PERSON_ID));
        assert_eq!(node.relations().len(), 1);
        // arguments are accepted and ignored: the same plan without them
        let bare = company_plan(
            "{ companies { edges { node { id people { __typename totalCount pageInfo { hasNextPage } edges { __typename cursor node { id company { id } } } } } } } }",
        )
        .unwrap();
        assert_eq!(plan, bare);
    }

    #[test]
    fn a_to_many_below_a_to_many_is_refused_through_any_chain() {
        // company -> people (to-many) -> company (to-one) -> people (to-many again)
        let m = company_plan(
            "{ companies { edges { node { people { edges { node { company { deletedAt people { totalCount } } } } } } } } }",
        )
        .unwrap_err()
        .0;
        assert!(
            m.contains("one-to-many relation below a one-to-many relation")
                && m.contains("BAD_USER_INPUT"),
            "{m}"
        );
    }

    #[test]
    fn a_to_many_below_a_to_one_is_planned_and_knows_whether_it_shows_deleted_at() {
        let with =
            plan("{ people { edges { node { company { deletedAt people { totalCount } } } } } }")
                .unwrap();
        let without =
            plan("{ people { edges { node { company { people { totalCount } } } } } }").unwrap();
        let shows = |plan: &ConnectionPlan| match &plan.node_plan().unwrap().items[0] {
            NodeItem::Relation { shows_deleted, .. } => *shows_deleted,
            other => panic!("{other:?}"),
        };
        assert!(shows(&with));
        assert!(!shows(&without));
        // the path of the to-many below the to-one
        let NodeItem::Relation { target, .. } = &with.node_plan().unwrap().items[0] else {
            panic!("a relation");
        };
        assert_eq!(target.to_many()[0].path, "company.people");
    }

    #[test]
    fn what_a_to_many_selection_may_not_hold_is_refused_by_name() {
        for (query, needle) in [
            (
                "{ companies { edges { node { people { totalCount minCreatedAt } } } } }",
                "aggregate field `minCreatedAt`",
            ),
            (
                "{ companies { edges { node { people { edges { cursor } } } } } }",
                "without `node`",
            ),
            (
                "{ companies { edges { node { x: people { totalCount } } } } }",
                "alias",
            ),
            (
                "{ companies { edges { node { people @skip(if: true) { totalCount } } } } }",
                "directive",
            ),
            (
                "{ companies { edges { node { people } } } }",
                "without fields",
            ),
            (
                "{ companies { edges { node { id(first: 1) } } } }",
                "argument",
            ),
        ] {
            let m = company_plan(query).expect_err(query).0;
            assert!(m.contains(needle), "{query}: {m}");
        }
        // an unknown name is null, as at the root
        let plan =
            company_plan("{ companies { edges { node { people { fooBar totalCount } } } } }")
                .unwrap();
        assert!(matches!(
            to_many_of(&plan).connection.items[0],
            ConnItem::Null { .. }
        ));
    }

    fn many_page(count: u64, rows: Vec<Value>) -> Related {
        let mut related = Related::new();
        related.insert_children(
            "people",
            Children::from_rows(
                "companyId",
                Some("deletedAt"),
                rows.into_iter().map(data).collect(),
            ),
        );
        let _ = count;
        related
    }

    #[test]
    fn a_to_many_is_shaped_with_the_connection_around_its_records() {
        let ws = workspace();
        let plan = company_plan(
            "{ companies { edges { node { id people { __typename totalCount pageInfo { __typename hasNextPage hasPreviousPage startCursor endCursor } edges { __typename cursor node { __typename id jobTitle } } } } } } }",
        )
        .unwrap();
        let node = plan.node_plan().unwrap();
        let related = many_page(
            1,
            vec![json!({"id": "p1", "companyId": "c1", "jobTitle": null, "deletedAt": null})],
        );
        let shaped = shape_node(&ws, node, &data(json!({"id": "c1"})), &related).unwrap();
        let cursor = crate::cursor::encode_cursor(&[], "p1");
        assert_eq!(
            shaped,
            json!({"id": "c1", "people": {
                "__typename": "PersonConnection", "totalCount": 1,
                "pageInfo": {"__typename": "PageInfo", "hasNextPage": false, "hasPreviousPage": false,
                             "startCursor": cursor, "endCursor": cursor},
                "edges": [{"__typename": "PersonEdge", "cursor": cursor,
                           "node": {"__typename": "Person", "id": "p1", "jobTitle": ""}}]}})
        );
        // a parent with no record: an empty connection
        let none = shape_node(&ws, node, &data(json!({"id": "c9"})), &related).unwrap();
        assert_eq!(
            none["people"],
            json!({"__typename": "PersonConnection", "totalCount": 0,
                   "pageInfo": {"__typename": "PageInfo", "hasNextPage": false, "hasPreviousPage": false,
                                "startCursor": null, "endCursor": null},
                   "edges": []})
        );
        // a parent with several, shown: refused; counted only: served
        let several = many_page(
            2,
            vec![
                json!({"id": "p1", "companyId": "c1"}),
                json!({"id": "p2", "companyId": "c1"}),
            ],
        );
        let m = shape_node(&ws, node, &data(json!({"id": "c1"})), &several)
            .unwrap_err()
            .0;
        assert!(
            m.contains("2 related records") && m.contains("no stated order"),
            "{m}"
        );
    }

    #[test]
    fn a_to_one_below_a_to_one_without_deleted_at_is_the_reference_copy() {
        // person -> company (to-one) -> people (to-many): with `deletedAt` selected on the company the
        // relation below is in the answer, without it the reference's copy has none
        let ws = workspace();
        let company = data(json!({"id": "c1", "name": "Acme", "deletedAt": null}));
        let mut related = Related::new();
        related.insert(Uuid::from_u128(COMPANY_ID), "c1".into(), company);
        related.insert_children(
            "company.people",
            Children::from_rows(
                "companyId",
                Some("deletedAt"),
                vec![data(json!({"id": "p1", "companyId": "c1"}))],
            ),
        );
        let person = data(json!({"id": "p1", "companyId": "c1"}));
        let with =
            plan("{ people { edges { node { company { deletedAt people { totalCount } } } } } }")
                .unwrap();
        let shaped = shape_node(&ws, with.node_plan().unwrap(), &person, &related).unwrap();
        assert_eq!(shaped["company"]["people"], json!({"totalCount": 1}));
        let without =
            plan("{ people { edges { node { company { people { totalCount } } } } } }").unwrap();
        let shaped = shape_node(&ws, without.node_plan().unwrap(), &person, &related).unwrap();
        assert_eq!(shaped["company"]["people"], json!({"totalCount": 0}));
    }

    #[test]
    fn a_soft_deleted_to_one_target_is_null_and_so_is_its_join_column() {
        let ws = workspace();
        let mut related = Related::new();
        related.insert(
            Uuid::from_u128(COMPANY_ID),
            "c1".into(),
            data(json!({"id": "c1", "name": "Gone", "deletedAt": "2026-11-01T00:00:00.000000Z"})),
        );
        let person = data(json!({"id": "p1", "companyId": "c1"}));
        let both = plan("{ people { edges { node { companyId company { id name } } } } }").unwrap();
        let shaped = shape_node(&ws, both.node_plan().unwrap(), &person, &related).unwrap();
        assert_eq!(shaped, json!({"companyId": null, "company": null}));
        // the column alone, without the relation selected, is what is stored
        let column = plan("{ people { edges { node { companyId } } } }").unwrap();
        let shaped = shape_node(&ws, column.node_plan().unwrap(), &person, &related).unwrap();
        assert_eq!(shaped, json!({"companyId": "c1"}));
        // a target that is not there at all: null relation, the column as stored
        let dangling = data(json!({"id": "p2", "companyId": "c9"}));
        let shaped = shape_node(&ws, both.node_plan().unwrap(), &dangling, &related).unwrap();
        assert_eq!(shaped, json!({"companyId": "c9", "company": null}));
    }

    #[test]
    fn a_record_five_relations_deep_is_the_references_depth_error() {
        let ws = workspace();
        let one = plan("{ people { edges { node { id } } } }").unwrap();
        let node = one.node_plan().unwrap();
        let person = data(json!({"id": "p1"}));
        assert!(shape_node_at(&ws, node, &person, &Related::new(), 4, false).is_ok());
        let error = shape_node_at(&ws, node, &person, &Related::new(), 5, false).unwrap_err();
        let rejection = error.1.expect("the reference's own error");
        assert_eq!(
            rejection.to_json(),
            json!({"message": "Maximum depth of 5 reached", "extensions": {
                "subCode": "MAX_DEPTH_REACHED", "userFriendlyMessage": "An error occurred.",
                "code": "BAD_USER_INPUT"}})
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
