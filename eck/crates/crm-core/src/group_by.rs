//! A group-by (`<plural>GroupBy`, the record query behind every board) - the pure part of WP-070 stage 1.
//!
//! The specification is `eck/docs/wp/WP-070-group-by.md` (its decisions are cited by number); the observation is
//! `eck/docs/upstream/15-group-by-observed.md` (its rules are cited by number).
//!
//! **Served in stage 1**, for every object (decision 1): ONE dimension that is a SELECT field or the join column `<name>Id`
//! of a many-to-one relation, given as a list of one object or as the one object the frontend sends; the list's `filter`;
//! `limit` (rule 20); the aggregates `totalCount` and `sum` of a NUMBER or of a currency's `amountMicros` (decision 9: exact,
//! one conversion); with `edges`, the records of a group ranked by `orderByForRecords` on `position` (and the list's `id`
//! tie-break) and cut to the rank window of rule 21; `pageInfo` (both booleans `false`; without `edges` its cursors are null).
//!
//! **Answered as the reference answers** (class A, word for word): the refusals of `compat/group-by-rules.json`, derived from
//! the recordings by `corpus/tools/derive-groupby-rules.mjs`. No sentence of the reference is written in this file.
//!
//! **Refused by name** (`eck_unsupported`), each with a reason code `group-by (<code>): ...` so that what is left can be counted:
//! every other dimension, two dimensions or none, an `orderBy` of the groups, any other aggregate, any other order of the
//! records, a non-null `viewId`, the undecided cut (decision 3), a stored value whose form cannot give the reference's
//! (decision 7), and a request that holds two validation failures (their order was never recorded).
//!
//! This module makes the plan (no store), groups the rows of the one read, computes the aggregates, ranks and cuts the records and
//! shapes a group. The executor (`crm-exec`) makes the one read and loads the relations.

use std::cmp::Ordering;
use std::collections::{BTreeMap, HashMap};
use std::sync::OnceLock;

use graphql_parser::query::{Selection, SelectionSet};
use serde_json::{Map, Value};
use uuid::Uuid;

use crate::aggregate;
use crate::document::{key_entries, Data, KeyKind};
use crate::leaf::LeafKind;
use crate::metadata::{FieldType, ObjectMetadata, RelationType, WorkspaceMetadata};
use crate::order::{self, OrderOptions, Term, TextOrder};
use crate::select::{
    plan_connection, shape_connection, ConnItem, ConnectionPlan, EdgeItem, NodeItem, NodePlan,
    PageData, PageInfoItem, PageRow, Related,
};
use crate::Unsupported;

/// The records of a group's page: ten, fixed, whatever `limit` says (rule 21).
pub const RECORDS_PER_GROUP: i64 = 10;

/// The largest integer a JSON number (an IEEE double) holds exactly: 2^53.
const EXACT_INTEGER_MAX: i128 = 9_007_199_254_740_992;

/// The arguments the field declares (rule 1).
const ARGUMENTS: [&str; 7] = [
    "groupBy",
    "filter",
    "orderBy",
    "orderByForRecords",
    "viewId",
    "limit",
    "offsetForRecords",
];

const EMBEDDED: &str = include_str!("../../../compat/group-by-rules.json");

type Sel = SelectionSet<'static, String>;

/// A refusal by name, with the reason code the counting of stage 2 starts from.
pub fn unserved(code: &str, detail: impl std::fmt::Display) -> Unsupported {
    Unsupported::new(format!("group-by ({code}): {detail}"))
}

/// The refusals of the data file, by id.
fn rules() -> Result<&'static Map<String, Value>, Unsupported> {
    static RULES: OnceLock<Option<Map<String, Value>>> = OnceLock::new();
    RULES
        .get_or_init(|| {
            serde_json::from_str::<Value>(EMBEDDED)
                .ok()
                .and_then(|file| file.get("refusals").and_then(Value::as_object).cloned())
        })
        .as_ref()
        .ok_or_else(|| unserved("data", "compat/group-by-rules.json does not load"))
}

/// The reference's error entry of one refusal of the data file, its placeholders filled: `{message, extensions}` in the recorded
/// key order. A placeholder the file does not name, or one it names and is not given, is a refusal by name (the file and this
/// code disagree).
pub fn refusal_entry(id: &str, params: &[(&str, &str)]) -> Result<Value, Unsupported> {
    let rule = rules()?.get(id).ok_or_else(|| {
        unserved(
            "data",
            format!("the refusal `{id}` is not in the data file"),
        )
    })?;
    let template = rule
        .get("message")
        .and_then(Value::as_str)
        .ok_or_else(|| unserved("data", format!("the refusal `{id}` has no message")))?;
    let extensions = rule
        .get("extensions")
        .filter(|e| e.is_object())
        .cloned()
        .ok_or_else(|| unserved("data", format!("the refusal `{id}` has no extensions")))?;
    let named: Vec<&str> = rule
        .get("placeholders")
        .and_then(Value::as_array)
        .map(|list| list.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default();
    let given: Vec<&str> = params.iter().map(|(name, _)| *name).collect();
    if named != given {
        return Err(unserved(
            "data",
            format!(
                "the refusal `{id}` names the placeholders {named:?}, the engine fills {given:?}"
            ),
        ));
    }
    let mut message = template.to_owned();
    for (name, value) in params {
        message = message.replacen(&format!("{{{name}}}"), value, 1);
    }
    let mut entry = Map::new();
    entry.insert("message".into(), Value::String(message));
    entry.insert("extensions".into(), extensions);
    Ok(Value::Object(entry))
}

// ---- the plan ---------------------------------------------------------------------------------------------------------------------

/// What a group is grouped by.
#[derive(Debug, Clone, PartialEq)]
pub struct Dimension {
    /// The stored key whose value is the dimension value (`stage`, `ownerId`).
    pub key: String,
    pub kind: DimensionKind,
}

#[derive(Debug, Clone, PartialEq)]
pub enum DimensionKind {
    /// A SELECT field: the option's value, a text, or null (rule 5).
    Select,
    /// The join column of a many-to-one relation: the target's id, or null (section 3.2). Served only where every non-null value
    /// names a live record of `target`: what the reference's join answers for a missing or soft-deleted target is not recorded.
    ForeignKey { target: Uuid },
}

/// `sum<Field>` of a NUMBER or `sum<Field>AmountMicros` of a CURRENCY.
#[derive(Debug, Clone, PartialEq)]
pub struct SumOf {
    /// The field, for messages and permissions.
    pub field: String,
    /// The path of the summed value below `data`.
    pub path: Vec<String>,
}

/// One field of the selection of a group, in the order selected.
#[derive(Debug, Clone, PartialEq)]
pub enum GroupItem {
    /// `groupByDimensionValues`.
    Dimensions { key: String },
    /// A served `sum`.
    Sum { key: String, sum: SumOf },
    /// What a group has in common with a list's connection: `__typename` (`<Object>Connection`, recorded), `totalCount`, `edges`,
    /// `pageInfo`, or a name the reference answers `null` (rule 2), planned by the list's own function, one field each.
    Connection(ConnectionPlan),
}

/// A group-by root field, compiled: everything the one read and the shaping need. No store call made it.
#[derive(Debug, Clone, PartialEq)]
pub struct GroupByPlan {
    pub dimension: Dimension,
    pub items: Vec<GroupItem>,
    /// The number of groups (rule 20).
    pub limit: u64,
    /// `offsetForRecords`, the same for every group (rule 21).
    pub offset: i64,
    /// The list's filter, as given.
    pub filter: Option<Value>,
    /// The ordering of the records (the client's `position` keys and the `id` tie-break), when `edges` are selected.
    pub records_order: Vec<Term>,
    /// How many of `records_order` the client gave (the rest is the tie-break, which is ours: decision 3 asks the client's keys).
    pub client_keys: usize,
}

/// What a group-by root field comes to before any store call.
#[derive(Debug, Clone, PartialEq)]
pub enum Planned {
    Plan(Box<GroupByPlan>),
    /// The reference's own refusal, word for word (the data file): the root field `null` and this error entry.
    Answer(Value),
}

impl GroupByPlan {
    /// True when `edges` are selected: only then are records ranked and `orderByForRecords` looked at (rule 22).
    pub fn wants_records(&self) -> bool {
        self.node_plan().is_some()
    }

    /// The plan of the records' nodes.
    pub fn node_plan(&self) -> Option<&NodePlan> {
        self.items.iter().find_map(|item| match item {
            GroupItem::Connection(plan) => plan.node_plan(),
            _ => None,
        })
    }

    /// The served sums.
    pub fn sums(&self) -> Vec<(&str, &SumOf)> {
        self.items
            .iter()
            .filter_map(|item| match item {
                GroupItem::Sum { key, sum } => Some((key.as_str(), sum)),
                _ => None,
            })
            .collect()
    }
}

fn capitalize(name: &str) -> String {
    let mut chars = name.chars();
    match chars.next() {
        Some(first) => format!("{}{}", first.to_uppercase(), chars.as_str()),
        None => String::new(),
    }
}

/// The served `sum` a selected name stands for, if any.
fn sum_of(object: &ObjectMetadata, name: &str) -> Option<SumOf> {
    let rest = name.strip_prefix("sum")?;
    object
        .fields
        .iter()
        .filter(|field| field.is_active && !field.field_type.is_relation())
        .find_map(|field| match field.field_type {
            FieldType::Number if capitalize(&field.name) == rest => Some(SumOf {
                field: field.name.clone(),
                path: vec![field.name.clone()],
            }),
            FieldType::Currency if format!("{}AmountMicros", capitalize(&field.name)) == rest => {
                Some(SumOf {
                    field: field.name.clone(),
                    path: vec![field.name.clone(), "amountMicros".into()],
                })
            }
            _ => None,
        })
}

/// The selection of a group, in order.
fn plan_items(
    workspace: &WorkspaceMetadata,
    object: &ObjectMetadata,
    selection: &Sel,
) -> Result<Vec<GroupItem>, Unsupported> {
    let mut items = Vec::new();
    let mut seen: Vec<&str> = Vec::new();
    for item in &selection.items {
        let Selection::Field(field) = item else {
            return Err(unserved(
                "selection",
                "a fragment in the selection of a group",
            ));
        };
        if let Some(alias) = &field.alias {
            return Err(unserved(
                "selection",
                format!("the alias `{alias}` in the selection of a group"),
            ));
        }
        if !field.directives.is_empty() || !field.arguments.is_empty() {
            return Err(unserved(
                "selection",
                format!("a directive or an argument on `{}` in a group", field.name),
            ));
        }
        let name = field.name.as_str();
        if seen.contains(&name) {
            return Err(unserved(
                "selection",
                format!("`{name}` selected twice in a group"),
            ));
        }
        seen.push(name);
        let leaf = field.selection_set.items.is_empty();
        if name == "groupByDimensionValues" {
            if !leaf {
                return Err(unserved(
                    "selection",
                    "a selection below `groupByDimensionValues`",
                ));
            }
            items.push(GroupItem::Dimensions {
                key: field.name.clone(),
            });
            continue;
        }
        if let Some(sum) = sum_of(object, name) {
            if !leaf {
                return Err(unserved("selection", format!("a selection below `{name}`")));
            }
            items.push(GroupItem::Sum {
                key: field.name.clone(),
                sum,
            });
            continue;
        }
        if aggregate::in_reference_schema(object, name) {
            return Err(unserved(
                "aggregate",
                format!(
                    "`{name}` of `{}` (stage 1 serves totalCount and sum)",
                    object.name_plural
                ),
            ));
        }
        let single = SelectionSet {
            span: selection.span,
            items: vec![item.clone()],
        };
        let plan = plan_connection(workspace, object, &single)
            .map_err(|refusal| unserved("selection", refusal.0))?;
        if plan
            .items
            .iter()
            .any(|item| matches!(item, ConnItem::Aggregate { .. }))
        {
            return Err(unserved(
                "aggregate",
                format!(
                    "`{name}` of `{}` (stage 1 serves totalCount and sum)",
                    object.name_plural
                ),
            ));
        }
        items.push(GroupItem::Connection(plan));
    }
    Ok(items)
}

/// What the arguments came to: the reference's refusals found (rule id and placeholders, in the order checked), and the refusals
/// by name.
#[derive(Default)]
struct Findings {
    answers: Vec<(&'static str, Vec<(&'static str, String)>)>,
    refused: Vec<Unsupported>,
}

impl Findings {
    fn answer(&mut self, id: &'static str, params: Vec<(&'static str, String)>) {
        self.answers.push((id, params));
    }
    fn refuse(&mut self, code: &str, detail: impl std::fmt::Display) {
        self.refused.push(unserved(code, detail));
    }
}

/// A key of the object that is a field's own name, by that name (active fields only).
fn field_named<'o>(
    object: &'o ObjectMetadata,
    name: &str,
) -> Option<&'o crate::metadata::FieldMetadata> {
    object.field_by_name(name)
}

/// The relation field whose join column is `key`, with its target.
fn join_column(object: &ObjectMetadata, key: &str) -> Option<(String, Option<Uuid>)> {
    key_entries(object)
        .into_iter()
        .find(|entry| entry.key == key && entry.kind == KeyKind::Join)
        .map(|entry| {
            (
                entry.field.name.clone(),
                entry
                    .field
                    .relation
                    .as_ref()
                    .and_then(|relation| relation.target_object_id),
            )
        })
}

/// `groupBy`: the one dimension, or what the reference answers, or a refusal by name.
fn dimension(
    object: &ObjectMetadata,
    value: Option<&Value>,
    found: &mut Findings,
) -> Option<Dimension> {
    let entries: Vec<&Value> = match value {
        None | Some(Value::Null) => {
            found.answer("missing_group_by", Vec::new());
            return None;
        }
        Some(Value::Array(items)) => items.iter().collect(),
        Some(single @ Value::Object(_)) => vec![single],
        Some(_) => {
            found.refuse(
                "dimension",
                "a `groupBy` that is neither a list nor an object",
            );
            return None;
        }
    };
    let [entry] = entries.as_slice() else {
        found.refuse(
            "dimensions",
            format!(
                "{} grouping entries (stage 1 serves one; none is one group of every row)",
                entries.len()
            ),
        );
        return None;
    };
    let Value::Object(map) = entry else {
        found.refuse("dimension", "a grouping entry that is not an object");
        return None;
    };
    if map.len() > 1 {
        // checked before any field is looked up (the port's order); recorded with two fields of the object
        if map
            .keys()
            .all(|key| field_named(object, key).is_some_and(|field| field.is_active))
        {
            found.answer("multiple_fields", Vec::new());
        } else {
            found.refuse(
                "dimension",
                "several keys in one grouping object, not all of them fields of the object (never recorded)",
            );
        }
        return None;
    }
    let Some((key, definition)) = map.iter().next() else {
        found.refuse("dimensions", "an empty grouping object (it adds no group)");
        return None;
    };
    if let Some(field) = field_named(object, key) {
        if !field.is_active {
            found.refuse("dimension", format!("the inactive field `{key}`"));
            return None;
        }
        match field.field_type {
            FieldType::Select => match definition {
                Value::Bool(true) => {
                    return Some(Dimension {
                        key: key.clone(),
                        kind: DimensionKind::Select,
                    })
                }
                Value::Bool(false) | Value::Null | Value::String(_) | Value::Number(_) => {
                    found.answer("invalid_definition", vec![("field", key.clone())]);
                }
                Value::Object(inner) if !inner.contains_key("unnest") => {
                    found.answer("nested_subfields", vec![("field", key.clone())]);
                }
                _ => found.refuse(
                    "dimension",
                    format!("`{key}` given {definition} (never recorded)"),
                ),
            },
            FieldType::Relation | FieldType::MorphRelation => found.refuse(
                "relation",
                format!("the relation `{key}` given whole or by a field of the related record (stage 1 serves its join column)"),
            ),
            FieldType::Date | FieldType::DateTime => found.refuse(
                "date",
                format!("the date field `{key}` (stage 2)"),
            ),
            ref other => found.refuse(
                "dimension",
                format!("the field `{key}` of type {other:?} (stage 1 serves a SELECT field and a join column)"),
            ),
        }
        return None;
    }
    if let Some((relation, target)) = join_column(object, key) {
        let Some(target) = target else {
            found.refuse(
                "relation",
                format!("the join column `{key}`: its target is not known"),
            );
            return None;
        };
        if target == object.id {
            found.refuse(
                "relation",
                format!("the join column `{key}` of a relation of `{}` to itself (its target check would read the object's table twice)", object.name_singular),
            );
            return None;
        }
        // only the join column of an ACTIVE, ordinary (not a morph relation's) many-to-one relation is a dimension: what the reference
        // does with the generated key of an inactive relation or of a morph relation's tail is not recorded (stage 1b, item 11)
        let ordinary = object.field_by_name(&relation).is_some_and(|field| {
            field.is_active
                && field.field_type == FieldType::Relation
                && field
                    .relation
                    .as_ref()
                    .is_some_and(|r| r.relation_type == Some(RelationType::ManyToOne))
        });
        if !ordinary {
            found.refuse(
                "relation",
                format!("the join column `{key}` of a relation that is not an active, ordinary many-to-one relation (an inactive one, or a morph relation's: never recorded)"),
            );
            return None;
        }
        if definition != &Value::Bool(true) {
            found.refuse(
                "relation",
                format!("the join column `{key}` given {definition} (never recorded)"),
            );
            return None;
        }
        return Some(Dimension {
            key: key.clone(),
            kind: DimensionKind::ForeignKey { target },
        });
    }
    found.answer("unidentified_field", vec![("field", key.clone())]);
    None
}

/// `limit` (rule 20): absent, null, 0, negative or not whole -> the default; a positive whole number as it is, with no maximum.
fn limit_of(value: Option<&Value>, default: u64, found: &mut Findings) -> u64 {
    match value {
        None | Some(Value::Null) => default,
        Some(Value::Number(n)) => {
            if let Some(whole) = n.as_u64() {
                if whole == 0 {
                    default
                } else {
                    whole
                }
            } else if n.as_i64().is_some() {
                default
            } else {
                match n.as_f64() {
                    Some(f) if f.fract() == 0.0 && f >= u64::MAX as f64 => u64::MAX,
                    Some(f) if f.fract() == 0.0 && f >= 1.0 => f as u64,
                    _ => default,
                }
            }
        }
        Some(Value::String(_)) => {
            found.answer("limit_not_number", Vec::new());
            default
        }
        Some(other) => {
            found.refuse("limit", format!("`limit: {other}` (never recorded)"));
            default
        }
    }
}

/// `offsetForRecords` (rule 21): absent or null 0; a whole number from -1 up as it is; a positive number with a fraction acts as
/// its whole part (1.5 as 1); anything else never recorded.
fn offset_of(value: Option<&Value>, found: &mut Findings) -> i64 {
    match value {
        None | Some(Value::Null) => 0,
        Some(Value::Number(n)) => {
            if let Some(whole) = n.as_i64() {
                if whole >= -1 {
                    return whole;
                }
            } else if n.as_u64().is_some() {
                return i64::MAX;
            } else if let Some(f) = n.as_f64() {
                if f > 0.0 {
                    return if f >= i64::MAX as f64 {
                        i64::MAX
                    } else {
                        f.trunc() as i64
                    };
                }
            }
            found.refuse(
                "offset",
                format!("`offsetForRecords: {n}` (never recorded)"),
            );
            0
        }
        Some(other) => {
            found.refuse(
                "offset",
                format!("`offsetForRecords: {other}` (never recorded)"),
            );
            0
        }
    }
}

/// Whether `text` holds a character no textual form of a UUID has (hex digits, hyphens, braces), and nothing that would need
/// escaping in the database's sentence: then the database refuses it as the recording shows.
fn surely_not_a_uuid(text: &str) -> bool {
    let plain = text
        .chars()
        .all(|c| !c.is_control() && c != '"' && c != '\\');
    plain
        && text
            .chars()
            .any(|c| !(c.is_ascii_hexdigit() || c == '-' || c == '{' || c == '}'))
}

/// `viewId` (decision 10).
fn view_of(value: Option<&Value>, found: &mut Findings) {
    match value {
        None | Some(Value::Null) => {}
        Some(Value::String(text)) if surely_not_a_uuid(text) => {
            found.answer("view_not_uuid", vec![("value", text.clone())]);
        }
        Some(other) => found.refuse(
            "view",
            format!("`viewId: {other}` (its effect with an ordinary filter is not observed)"),
        ),
    }
}

/// `orderByForRecords` with `edges` selected (rule 22): `position` with a direction is served; what the reference refuses is
/// answered; anything else is stage 2.
fn records_order_check(object: &ObjectMetadata, value: Option<&Value>, found: &mut Findings) {
    let entries: Vec<&Value> = match value {
        None | Some(Value::Null) => return,
        Some(Value::Array(items)) => items.iter().collect(),
        Some(single @ Value::Object(_)) => vec![single],
        Some(other) => {
            found.refuse("records-order", format!("`orderByForRecords: {other}`"));
            return;
        }
    };
    for entry in entries {
        let Value::Object(map) = entry else {
            found.refuse(
                "records-order",
                "an `orderByForRecords` entry that is not an object",
            );
            continue;
        };
        let mut keys = map.iter();
        let (Some((key, direction)), None) = (keys.next(), keys.next()) else {
            found.refuse(
                "records-order",
                format!("an `orderByForRecords` entry with {} keys", map.len()),
            );
            continue;
        };
        let is_field = object.field_by_name(key).is_some() || join_column(object, key).is_some();
        if !is_field {
            found.answer("records_order_unknown_field", vec![("field", key.clone())]);
            continue;
        }
        let is_position = object
            .field_by_name(key)
            .is_some_and(|field| field.field_type == FieldType::Position && key == "position");
        if !is_position {
            found.refuse(
                "records-order",
                format!("ordering the records by `{key}` (stage 1 serves `position`)"),
            );
            continue;
        }
        match direction {
            Value::String(text) if order::Direction::parse(text).is_some() => {}
            Value::String(_) => {
                found.answer("records_order_direction", vec![("field", key.clone())]);
            }
            other => found.refuse(
                "records-order",
                format!("`position` given {other} in `orderByForRecords` (never recorded)"),
            ),
        }
    }
}

/// Compiles a group-by root field: its selection, then its arguments. No store call.
///
/// A refusal of the reference is answered only when it is the one thing wrong with the request: with the selection planned, no
/// argument refused by name and no second refusal of the reference (which of two the reference reports first was never
/// recorded). The filter is compiled by the executor (the list's compiler): a filter that is rejected beside an answer found here
/// is refused by name there.
pub fn plan(
    workspace: &WorkspaceMetadata,
    object: &ObjectMetadata,
    selection: &Sel,
    arguments: &Map<String, Value>,
    default_limit: u64,
) -> Result<Planned, Unsupported> {
    let items = plan_items(workspace, object, selection)?;
    let get = |name: &str| arguments.get(name);
    let mut found = Findings::default();
    for name in arguments.keys() {
        if !ARGUMENTS.contains(&name.as_str()) {
            found.answer("argument_not_allowed", vec![("argument", name.clone())]);
        }
    }
    let dimension = dimension(object, get("groupBy"), &mut found);
    let limit = limit_of(get("limit"), default_limit, &mut found);
    let offset = offset_of(get("offsetForRecords"), &mut found);
    view_of(get("viewId"), &mut found);
    match get("orderBy") {
        None | Some(Value::Null) => {}
        Some(Value::Array(items)) if items.is_empty() => {}
        Some(_) => found.refuse("group-order", "an `orderBy` of the groups (stage 2)"),
    }
    let wants_records = items.iter().any(|item| match item {
        GroupItem::Connection(plan) => plan.node_plan().is_some(),
        _ => false,
    });
    if wants_records {
        records_order_check(object, get("orderByForRecords"), &mut found);
    }
    if let Some(first) = found.refused.into_iter().next() {
        return Err(first);
    }
    match found.answers.as_slice() {
        [] => {}
        [(id, params)] => {
            let params: Vec<(&str, &str)> = params.iter().map(|(n, v)| (*n, v.as_str())).collect();
            return Ok(Planned::Answer(refusal_entry(id, &params)?));
        }
        several => {
            let ids: Vec<&str> = several.iter().map(|(id, _)| *id).collect();
            return Err(unserved(
                "validation-order",
                format!("the request holds several refusals of the reference ({ids:?}); which it reports first was never recorded"),
            ));
        }
    }
    let Some(dimension) = dimension else {
        return Err(unserved("dimension", "no dimension"));
    };
    let (records_order, client_keys) = if wants_records {
        let given = get("orderByForRecords").filter(|v| !v.is_null());
        let client_keys = match given {
            None => 0,
            Some(Value::Array(items)) => items.len(),
            Some(_) => 1,
        };
        let terms = order::compile_in(
            workspace,
            object,
            given,
            &OrderOptions {
                text: TextOrder::Refuse,
            },
        )
        .map_err(|refusal| unserved("records-order", refusal.0))?;
        (terms, client_keys)
    } else {
        (Vec::new(), 0)
    };
    for term in &records_order {
        if term.via.is_some() || !matches!(term.leaf.kind, LeafKind::Number | LeafKind::Uuid) {
            return Err(unserved(
                "records-order",
                format!("ordering the records by `{}`", term.leaf.display),
            ));
        }
    }
    // The reference's cursor of a group's record holds an order key only when the node selects it (`records.probe.fSelect.null`:
    // ordered by `position`, `position` not selected, the cursor `{"id": ...}`; every recording that selects it shows it). One
    // recording: a cursor whose order key the node does not select is refused by name rather than made by that one observation.
    let shows_cursor = items.iter().any(|item| match item {
        GroupItem::Connection(plan) => plan.items.iter().any(|conn| match conn {
            ConnItem::Edges { items, .. } => {
                items.iter().any(|e| matches!(e, EdgeItem::Cursor { .. }))
            }
            ConnItem::PageInfo { items, .. } => items.iter().any(|p| {
                matches!(
                    p,
                    PageInfoItem::StartCursor { .. } | PageInfoItem::EndCursor { .. }
                )
            }),
            _ => false,
        }),
        _ => false,
    });
    if shows_cursor && wants_records {
        let selected: Vec<&str> = items
            .iter()
            .filter_map(|item| match item {
                GroupItem::Connection(plan) => plan.node_plan(),
                _ => None,
            })
            .flat_map(|node| {
                node.items.iter().filter_map(|n| match n {
                    NodeItem::Value { stored_key, .. } => Some(stored_key.as_str()),
                    _ => None,
                })
            })
            .collect();
        for term in records_order.iter().take(client_keys) {
            let key = term.leaf.path.first().map(String::as_str).unwrap_or("");
            if !selected.contains(&key) {
                return Err(unserved(
                    "records-order",
                    format!(
                        "a cursor of records ordered by `{}`, which the node does not select (the reference then leaves it out of the cursor: one recording)",
                        term.leaf.display
                    ),
                ));
            }
        }
    }
    Ok(Planned::Plan(Box::new(GroupByPlan {
        dimension,
        items,
        limit,
        offset,
        filter: get("filter").filter(|v| !v.is_null()).cloned(),
        records_order,
        client_keys,
    })))
}

// ---- grouping, aggregates, ranking, the window --------------------------------------------------------------------------------------

/// One group of the answer, before shaping.
#[derive(Debug, Clone)]
pub struct Group {
    /// The dimension value as the reference gives it (decision 7).
    pub value: Value,
    pub rows: Vec<Data>,
}

/// The dimension value of a stored row (decision 7): a SELECT's option text or a join column's id, as stored; null when absent.
pub fn dimension_value(dimension: &Dimension, row: &Data) -> Result<Value, Unsupported> {
    match row.get(&dimension.key) {
        None | Some(Value::Null) => Ok(Value::Null),
        Some(Value::String(text)) => Ok(Value::String(text.clone())),
        Some(other) => Err(unserved(
            "value",
            format!(
                "a stored value of `{}` that is not a text ({other}): its raw form in the reference is not known",
                dimension.key
            ),
        )),
    }
}

/// The rows of the one read, grouped, in our own order (decision 3: ascending by the raw value, the null group first; not
/// contract), and cut to `limit` - which is refused when it would cut, since no `orderBy` decides which groups are kept.
pub fn group_rows(plan: &GroupByPlan, rows: Vec<Data>) -> Result<Vec<Group>, Unsupported> {
    let mut by_value: BTreeMap<Option<String>, Vec<Data>> = BTreeMap::new();
    for row in rows {
        let key = match dimension_value(&plan.dimension, &row)? {
            Value::String(text) => Some(text),
            _ => None,
        };
        by_value.entry(key).or_default().push(row);
    }
    if by_value.len() as u64 > plan.limit {
        return Err(unserved(
            "cut",
            format!(
                "{} groups and `limit` {}, with no `orderBy`: which groups the reference keeps is not a function of the rows (decision 3)",
                by_value.len(),
                plan.limit
            ),
        ));
    }
    Ok(by_value
        .into_iter()
        .map(|(key, rows)| Group {
            value: key.map_or(Value::Null, Value::String),
            rows,
        })
        .collect())
}

/// The value at `path` below a row, or null.
fn at<'a>(row: &'a Data, path: &[String]) -> Option<&'a Value> {
    let (first, rest) = path.split_first()?;
    let mut value = row.get(first)?;
    for segment in rest {
        value = value.get(segment)?;
    }
    Some(value)
}

/// `sum` over a group (decision 9, stage 1b item 10): served only where its value cannot depend on the order the reference adds in, nor
/// on a value that was rounded when it was imported: every stored value a whole number with an absolute value strictly below 2^53,
/// and the sum of the absolute values strictly below 2^53 (then every partial sum, in any order, is exact). Anything else is refused by
/// name (`group-by (aggregate)`). The sum is made in whole numbers and converted once. An all-null group answers null (section 3.9).
pub fn sum(rows: &[Data], of: &SumOf) -> Result<Value, Unsupported> {
    let refuse = |why: String| unserved("aggregate", format!("`sum` of `{}`: {why}", of.field));
    let mut total: i128 = 0;
    let mut magnitude: i128 = 0;
    let mut any = false;
    for row in rows {
        let Some(value) = at(row, &of.path).filter(|v| !v.is_null()) else {
            continue;
        };
        let Value::Number(n) = value else {
            return Err(refuse("a stored value that is not a number".into()));
        };
        let whole: i128 = if let Some(i) = n.as_i64() {
            i128::from(i)
        } else if let Some(u) = n.as_u64() {
            i128::from(u)
        } else {
            match n.as_f64() {
                Some(f) if f.fract() == 0.0 && f.abs() < EXACT_INTEGER_MAX as f64 => f as i128,
                _ => {
                    return Err(refuse(format!(
                        "the stored value {n} is not a whole number below 2^53"
                    )))
                }
            }
        };
        if whole.abs() >= EXACT_INTEGER_MAX {
            return Err(refuse(format!(
                "the stored value {n} is not below 2^53 (the import may have rounded it)"
            )));
        }
        total += whole;
        magnitude += whole.abs();
        any = true;
        if magnitude >= EXACT_INTEGER_MAX {
            return Err(refuse(
                "the values added are together beyond 2^53: the reference's double may round, and in an order of its own".into(),
            ));
        }
    }
    if !any {
        return Ok(Value::Null);
    }
    let total = i64::try_from(total).map_err(|_| refuse("a sum outside 64 bits".into()))?;
    Ok(Value::from(total))
}

/// Two stored values of one ordering term, compared typed (decision 4); null and absent are equal to each other.
fn compare_values(
    kind: LeafKind,
    a: Option<&Value>,
    b: Option<&Value>,
) -> Result<Ordering, Unsupported> {
    let a = a.filter(|v| !v.is_null());
    let b = b.filter(|v| !v.is_null());
    match (a, b) {
        (None, None) => Ok(Ordering::Equal),
        (None, Some(_)) => Ok(Ordering::Less),
        (Some(_), None) => Ok(Ordering::Greater),
        (Some(a), Some(b)) => match (kind, a, b) {
            (LeafKind::Number, Value::Number(x), Value::Number(y)) => {
                if let (Some(x), Some(y)) = (x.as_i64(), y.as_i64()) {
                    Ok(x.cmp(&y))
                } else {
                    match (x.as_f64(), y.as_f64()) {
                        (Some(x), Some(y)) => x
                            .partial_cmp(&y)
                            .ok_or_else(|| unserved("value", "a number that does not compare")),
                        _ => Err(unserved("value", "a number that does not compare")),
                    }
                }
            }
            (LeafKind::Uuid, Value::String(x), Value::String(y)) => Ok(x.cmp(y)),
            _ => Err(unserved(
                "value",
                format!("an ordering value that is not of its kind ({a} against {b})"),
            )),
        },
    }
}

/// `a` against `b` by one term: the direction, with the null placement its word says (nulls are "less" in `compare_values`).
fn compare_by(term: &Term, a: &Data, b: &Data) -> Result<Ordering, Unsupported> {
    let x = at(a, &term.leaf.path);
    let y = at(b, &term.leaf.path);
    let x_null = !matches!(x, Some(v) if !v.is_null());
    let y_null = !matches!(y, Some(v) if !v.is_null());
    if x_null != y_null {
        let null_first = term.direction.nulls_first();
        return Ok(match (x_null, null_first) {
            (true, true) | (false, false) => Ordering::Less,
            _ => Ordering::Greater,
        });
    }
    let ordering = compare_values(term.leaf.kind, x, y)?;
    Ok(if term.direction.ascending() {
        ordering
    } else {
        ordering.reverse()
    })
}

fn compare_rows(terms: &[Term], a: &Data, b: &Data) -> Result<Ordering, Unsupported> {
    for term in terms {
        let ordering = compare_by(term, a, b)?;
        if ordering != Ordering::Equal {
            return Ok(ordering);
        }
    }
    Ok(Ordering::Equal)
}

/// The records of a group's page (decision 4, rule 21): the rows ranked by the plan's ordering, ranks `offset + 1 .. offset + 10`.
/// When the group has records outside the window, the client's keys must tell the rows apart at each edge of the window; if they
/// do not (or the client gave none), which records the reference shows is not a function of the rows: refused (decision 3).
pub fn window(plan: &GroupByPlan, mut rows: Vec<Data>) -> Result<Vec<Data>, Unsupported> {
    let mut failure: Option<Unsupported> = None;
    rows.sort_by(|a, b| match compare_rows(&plan.records_order, a, b) {
        Ok(ordering) => ordering,
        Err(e) => {
            failure.get_or_insert(e);
            Ordering::Equal
        }
    });
    if let Some(e) = failure {
        return Err(e);
    }
    let n = rows.len() as i64;
    let start = plan.offset.max(0).min(n);
    let end = plan.offset.saturating_add(RECORDS_PER_GROUP).clamp(0, n);
    if start >= end {
        return Ok(Vec::new());
    }
    let client = plan
        .records_order
        .get(..plan.client_keys)
        .unwrap_or(&plan.records_order);
    for edge in [start, end] {
        if edge <= 0 || edge >= n {
            continue;
        }
        let (Some(before), Some(after)) = (rows.get((edge - 1) as usize), rows.get(edge as usize))
        else {
            continue;
        };
        if compare_rows(client, before, after)? == Ordering::Equal {
            return Err(unserved(
                "cut",
                format!(
                    "the records of a group at the edge of the window (rank {edge}) are not told apart by `orderByForRecords`: which the reference shows is not a function of the rows (decision 3)"
                ),
            ));
        }
    }
    Ok(rows
        .into_iter()
        .skip(start as usize)
        .take((end - start) as usize)
        .collect())
}

/// One group, shaped as selected: its dimension values, sums, `totalCount`, records (`page`, with the list's cursors) and
/// `pageInfo` (both booleans false, rule 25; null cursors when `edges` are not selected, as recorded).
pub fn shape_group(
    workspace: &WorkspaceMetadata,
    plan: &GroupByPlan,
    value: &Value,
    total: u64,
    sums: &HashMap<String, Value>,
    page: Vec<PageRow>,
    related: &Related,
) -> Result<Value, Unsupported> {
    let data = PageData {
        rows: if plan.wants_records() {
            page
        } else {
            Vec::new()
        },
        total_count: Some(total),
        aggregates: HashMap::new(),
        has_next_page: false,
        has_previous_page: false,
    };
    let mut out = Map::new();
    for item in &plan.items {
        match item {
            GroupItem::Dimensions { key } => {
                out.insert(key.clone(), Value::Array(vec![value.clone()]));
            }
            GroupItem::Sum { key, .. } => {
                let v = sums
                    .get(key)
                    .cloned()
                    .ok_or_else(|| unserved("aggregate", format!("`{key}` was not computed")))?;
                out.insert(key.clone(), v);
            }
            GroupItem::Connection(connection) => {
                if let Value::Object(map) = shape_connection(workspace, connection, &data, related)?
                {
                    out.extend(map);
                }
            }
        }
    }
    Ok(Value::Object(out))
}

#[cfg(test)]
mod tests;
