//! A group-by (`<plural>GroupBy`, the record query behind every board) - the pure part of WP-070 stage 1.
//!
//! The specification is `eck/docs/wp/WP-070-group-by.md` (its decisions are cited by number); the observation is
//! `eck/docs/upstream/15-group-by-observed.md` (its rules are cited by number).
//!
//! **Served** (stage 1, widened in stage 2a), for every object (decision 1): ONE dimension, given as a list of one object or as the
//! one object the frontend sends - a field of any kind the stored form gives exactly (`dimension.rs`) or the join column
//! `<name>Id` of a many-to-one relation; the list's `filter`; `limit` (rule 20); `orderBy` of the groups (`group_order.rs`);
//! the aggregates (`metrics.rs`, decision 9: exact, one conversion); with `edges`, the records of a group ranked by
//! `orderByForRecords` on `position` (and the list's `id` tie-break) and cut to the rank window of rule 21; `pageInfo` (both
//! booleans `false`; without `edges` its cursors are null).
//!
//! **Answered as the reference answers** (class A, word for word): the refusals of `compat/group-by-rules.json`, derived from
//! the recordings by `corpus/tools/derive-groupby-rules.mjs`. No sentence of the reference is written in this file.
//!
//! Stage 2b adds the date dimensions (`date.rs`: DAY, WEEK, MONTH, QUARTER, YEAR in the zone given, the "of the" names, a DATE with no
//! zone), several dimensions (one slot per grouping, in the order given: the groups are the combinations that occur) and the
//! records ordered by any key the list orders by, text by the reference's collation.
//!
//! **Refused by name** (`eck_unsupported`), each with a reason code `group-by (<code>): ...` so that what is left can be counted:
//! no dimension, a date NONE of a DATE_TIME and the date inputs no recording shows, an order of the groups no recording shows, an
//! aggregate the stored form cannot give exactly, an order of the records by a relation's field, a SELECT or a DATE, a non-null
//! `viewId`, the undecided cut (decision 3), a stored value whose form cannot give the reference's (decision 7), and a request
//! that holds two validation failures (their order was never recorded).
//!
//! This module makes the plan (no store), groups the rows of the one read, computes the aggregates, ranks and cuts the records and
//! shapes a group. The executor (`crm-exec`) makes the one read and loads the relations.

use std::cmp::Ordering;
use std::collections::HashMap;
use std::sync::OnceLock;

use graphql_parser::query::{Selection, SelectionSet};
use serde_json::{Map, Value};
use uuid::Uuid;

use crate::document::{key_entries, Data, KeyKind};
use crate::leaf::LeafKind;
use crate::metadata::{
    composite_sub_fields, FieldMetadata, FieldType, ObjectMetadata, RelationType, WorkspaceMetadata,
};
use crate::order::{self, OrderOptions, Term, TextOrder};
use crate::select::{
    plan_group_connection, shape_connection, ConnItem, ConnectionPlan, EdgeItem, NodeItem,
    NodePlan, PageData, PageInfoItem, PageRow, Related,
};
use crate::Unsupported;

mod date;
mod dimension;
mod group_order;
mod metrics;

pub use date::{
    DateDimension, DateSource, Granularity, NoZones, Transition, WeekStart, Zone, ZoneLookup,
    ZoneOffsets, ZoneRules,
};
pub use dimension::{dimension_value, Dimension, DimensionKind};
pub use group_order::{GroupOrderKey, OrderSource};
pub use metrics::{metric_of, metric_value, sum, ExtremeKind, Metric, SumOf};

/// The records of a group's page: ten, fixed, whatever `limit` says (rule 21).
pub const RECORDS_PER_GROUP: i64 = 10;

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
    entry.insert("extensions".into(), filled(extensions, params));
    Ok(Value::Object(entry))
}

/// `value` with the placeholders of `params` filled in every text of it (the data file puts them in an extension where the reference's
/// text names the field).
fn filled(value: Value, params: &[(&str, &str)]) -> Value {
    match value {
        Value::String(mut text) => {
            for (name, replacement) in params {
                text = text.replace(&format!("{{{name}}}"), replacement);
            }
            Value::String(text)
        }
        Value::Object(map) => Value::Object(
            map.into_iter()
                .map(|(key, inner)| (key, filled(inner, params)))
                .collect(),
        ),
        other => other,
    }
}

/// What is wrong in a filter that the compiler refuses by name: the key that is no field, the `in: []` (stage 2c).
enum FilterIssue {
    UnknownField(String),
    EmptyIn(String),
}

fn filter_issues(object: &ObjectMetadata, filter: &Value, issues: &mut Vec<FilterIssue>) {
    let Value::Object(map) = filter else {
        return;
    };
    for (key, value) in map {
        match key.as_str() {
            "and" | "or" | "not" => match value {
                Value::Array(items) => items
                    .iter()
                    .for_each(|item| filter_issues(object, item, issues)),
                other => filter_issues(object, other, issues),
            },
            _ if field_named(object, key).is_some() || join_column(object, key).is_some() => {
                if let Value::Object(operators) = value {
                    if operators
                        .get("in")
                        .and_then(Value::as_array)
                        .is_some_and(Vec::is_empty)
                    {
                        issues.push(FilterIssue::EmptyIn(key.clone()));
                    }
                }
            }
            _ => issues.push(FilterIssue::UnknownField(key.clone())),
        }
    }
}

/// The reference's own answer to a filter the compiler refused by name (`why`), where the recordings give it: a key that is no field
/// (`filter.unknown.field`) or an `in: []` (`filter.stage.in.empty`), when that is the one thing wrong with the filter. The two
/// sentences that show the database's own error (a value that is no option, a number for a SELECT) are never copied.
pub fn filter_rejection(
    object: &ObjectMetadata,
    filter: Option<&Value>,
    why: &Unsupported,
) -> Result<Option<crate::Rejection>, Unsupported> {
    let Some(filter) = filter else {
        return Ok(None);
    };
    let mut issues = Vec::new();
    filter_issues(object, filter, &mut issues);
    let entry = match issues.as_slice() {
        [FilterIssue::EmptyIn(field)]
            if why.0.contains("an empty list (the reference refuses it)") =>
        {
            refusal_entry("filter_in_empty", &[("field", field.as_str())])?
        }
        [FilterIssue::UnknownField(field)] if why.0.contains("is not a field of") => refusal_entry(
            "filter_unknown_field",
            &[
                ("field", field.as_str()),
                ("object", object.name_singular.as_str()),
            ],
        )?,
        _ => return Ok(None),
    };
    let text = |value: Option<&Value>| value.and_then(Value::as_str).map(str::to_owned);
    let extensions = entry.get("extensions");
    let (Some(message), Some(sub_code), Some(friendly), Some(code)) = (
        text(entry.get("message")),
        text(extensions.and_then(|e| e.get("subCode"))),
        text(extensions.and_then(|e| e.get("userFriendlyMessage"))),
        text(extensions.and_then(|e| e.get("code"))),
    ) else {
        return Err(unserved(
            "data",
            "a filter refusal of the data file lacks a part",
        ));
    };
    Ok(Some(crate::Rejection {
        message,
        sub_code,
        user_friendly_message: friendly,
        code,
    }))
}

// ---- the plan ----------------------------------------------------------------------------------------------------------------------

/// One field of the selection of a group, in the order selected.
#[derive(Debug, Clone, PartialEq)]
pub enum GroupItem {
    /// `groupByDimensionValues`.
    Dimensions { key: String },
    /// An aggregate: `totalCount` is not one (it is the list's own); `sum`, `avg`, `min`, `max`, the count and percentage family.
    Metric { key: String, metric: Metric },
    /// What a group has in common with a list's connection: `__typename` (`<Object>GroupByConnection`, recorded), `totalCount`, `edges`,
    /// `pageInfo`, or a name the reference answers `null` (rule 2), planned by the list's own function, one field each.
    Connection(ConnectionPlan),
}

/// A group-by root field, compiled: everything the one read and the shaping need. No store call made it.
#[derive(Debug, Clone, PartialEq)]
pub struct GroupByPlan {
    /// One dimension per grouping entry, in the order given (rule 8): a group is a combination of their values.
    pub dimensions: Vec<Dimension>,
    pub items: Vec<GroupItem>,
    /// The number of groups (rule 20).
    pub limit: u64,
    /// `offsetForRecords`, the same for every group (rule 21).
    pub offset: i64,
    /// The list's filter, as given.
    pub filter: Option<Value>,
    /// The order of the groups (`orderBy`), empty for none (rule 15).
    pub group_order: Vec<GroupOrderKey>,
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
                GroupItem::Metric {
                    key,
                    metric: Metric::Sum(sum),
                } => Some((key.as_str(), sum)),
                _ => None,
            })
            .collect()
    }

    /// The aggregates of the selection, by the key they answer under.
    pub fn metrics(&self) -> Vec<(&str, &Metric)> {
        self.items
            .iter()
            .filter_map(|item| match item {
                GroupItem::Metric { key, metric } => Some((key.as_str(), metric)),
                _ => None,
            })
            .collect()
    }

    /// The stored keys the one read must project for the grouping and the aggregates: every dimension's and every aggregate's.
    pub fn stored_keys(&self) -> Vec<String> {
        let mut keys = self.measured_keys();
        keys.extend(self.grouped_keys());
        keys.sort();
        keys.dedup();
        keys
    }

    /// The stored key of every dimension.
    pub fn grouped_keys(&self) -> Vec<String> {
        self.dimensions.iter().map(|d| d.key.clone()).collect()
    }

    /// The stored keys the aggregates read.
    pub fn measured_keys(&self) -> Vec<String> {
        let mut keys = Vec::new();
        for (_, metric) in self.metrics() {
            keys.extend(metric.keys());
        }
        // an aggregate the order reads but the selection does not
        for order in &self.group_order {
            if let OrderSource::Metric { metric, .. } = &order.source {
                keys.extend(metric.keys());
            }
        }
        keys.sort();
        keys.dedup();
        keys
    }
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
        // `totalCount` is the list's own; every other aggregate the reference knows is made here, or refused by name
        if name != "totalCount" {
            if let Some(metric) = metrics::metric_of(object, name)? {
                if !leaf {
                    return Err(unserved("selection", format!("a selection below `{name}`")));
                }
                items.push(GroupItem::Metric {
                    key: field.name.clone(),
                    metric,
                });
                continue;
            }
        }
        let single = SelectionSet {
            span: selection.span,
            items: vec![item.clone()],
        };
        let plan = plan_group_connection(workspace, object, &single)
            .map_err(|refusal| unserved("selection", refusal.0))?;
        if plan
            .items
            .iter()
            .any(|item| matches!(item, ConnItem::Aggregate { .. }))
        {
            return Err(unserved(
                "aggregate",
                format!("`{name}` of `{}`", object.name_plural),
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

/// What one grouping entry comes to.
enum Entry {
    Dimension(Dimension),
    /// An entry that adds no dimension: `{}` and a composite given `{}`. Recorded only alone (`validate.empty.*`,
    /// `validate.composite.noSub`): the one group of every row.
    Nothing,
}

/// `groupBy`: one dimension per grouping entry (a list, or the one object the frontend sends), each as a single grouping is
/// planned; or what the reference answers, or a refusal by name. A refusal or an answer in any entry is the plan's. No entry at all
/// (`[]`, `[{}]`, `{}`, `[{amount: {}}]`) is no dimension: the one group of every row.
fn dimensions(
    workspace: &WorkspaceMetadata,
    object: &ObjectMetadata,
    value: Option<&Value>,
    zones: &dyn ZoneRules,
    found: &mut Findings,
) -> Option<Vec<Dimension>> {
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
    let mut planned = Vec::with_capacity(entries.len());
    let mut empty = 0usize;
    let mut complete = true;
    for entry in &entries {
        match one_dimension(workspace, object, entry, zones, found) {
            Some(Entry::Dimension(dimension)) => planned.push(dimension),
            Some(Entry::Nothing) => empty += 1,
            None => complete = false,
        }
    }
    if complete && empty > 0 && entries.len() > 1 {
        found.refuse(
            "dimensions",
            "an entry that adds no dimension beside other entries (recorded alone only)",
        );
        return None;
    }
    complete.then_some(planned)
}

/// One grouping entry: a single-key object naming a field, a part of a composite field or a join column.
fn one_dimension(
    workspace: &WorkspaceMetadata,
    object: &ObjectMetadata,
    entry: &Value,
    zones: &dyn ZoneRules,
    found: &mut Findings,
) -> Option<Entry> {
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
        return Some(Entry::Nothing);
    };
    if let Some(field) = field_named(object, key) {
        if !field.is_active {
            found.refuse("dimension", format!("the inactive field `{key}`"));
            return None;
        }
        // the reference knows a morph relation by the fields it stands for, never by its own name
        if field.is_morph_head() {
            found.answer("unidentified_field", vec![("field", key.clone())]);
            return None;
        }
        // whatever the definition (`validate.deletedAt` is given a date input), one sentence
        match groupable(workspace, field) {
            Some(true) => {}
            Some(false) => {
                found.answer("field_not_supported", vec![("field", key.clone())]);
                return None;
            }
            None => {
                found.refuse("dimension", system_unsaid(key));
                return None;
            }
        }
        match field.field_type {
            FieldType::Select if definition != &Value::Bool(true) => match definition {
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
            // a text given an object (`validate.date.on.nondate`: a date input): the SELECT's sentence
            FieldType::Text if matches!(definition, Value::Object(_)) => {
                found.answer("nested_subfields", vec![("field", key.clone())]);
            }
            FieldType::Relation | FieldType::MorphRelation => {
                relation_given(workspace, field, key, definition, found)
            }
            FieldType::Date | FieldType::DateTime => {
                return date::plan(key, &field.field_type, definition, zones, found)
                    .map(Entry::Dimension);
            }
            _ => {
                if let Value::Object(parts) = definition {
                    if field.field_type.is_composite() {
                        match composite_parts(key, field, parts, found) {
                            Parts::Nothing => return Some(Entry::Nothing),
                            Parts::Answered => return None,
                            Parts::One => {}
                        }
                    }
                }
                match dimension::of_field(object, key, definition) {
                    Ok(dimension) => return Some(Entry::Dimension(dimension)),
                    Err(why) => found.refuse("dimension", why),
                }
            }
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
        match object
            .field_by_name(&relation)
            .and_then(|field| groupable(workspace, field))
        {
            Some(true) => {}
            Some(false) => {
                found.answer("field_not_supported", vec![("field", key.clone())]);
                return None;
            }
            None => {
                found.refuse("dimension", system_unsaid(key));
                return None;
            }
        }
        if definition != &Value::Bool(true) {
            found.refuse(
                "relation",
                format!("the join column `{key}` given {definition} (never recorded)"),
            );
            return None;
        }
        return Some(Entry::Dimension(Dimension {
            key: key.clone(),
            path: vec![key.clone()],
            kind: DimensionKind::ForeignKey { target },
        }));
    }
    found.answer("unidentified_field", vec![("field", key.clone())]);
    None
}

/// `isFieldMetadataSupportedInGroupBy`: not the types that cannot be grouped, not a one-to-many relation, not four names, and no system
/// field but who and when made or changed the record. `None`: it hangs on whether the field is a system one, and the definitions do not
/// say.
fn groupable(workspace: &WorkspaceMetadata, field: &FieldMetadata) -> Option<bool> {
    let (name, field_type) = (field.name.as_str(), &field.field_type);
    let to_many = field
        .relation
        .as_ref()
        .is_some_and(|relation| relation.relation_type == Some(RelationType::OneToMany));
    if to_many
        || matches!(
            field_type,
            FieldType::Position | FieldType::TsVector | FieldType::RawJson | FieldType::Files
        )
    {
        return Some(false);
    }
    let made_or_changed = match field_type {
        FieldType::Date | FieldType::DateTime => matches!(name, "createdAt" | "updatedAt"),
        FieldType::Actor => matches!(name, "createdBy" | "updatedBy"),
        _ => false,
    };
    if made_or_changed {
        return Some(true);
    }
    if matches!(name, "id" | "deletedAt" | "searchVector" | "createdBy") {
        return Some(false);
    }
    workspace.is_system_field(field).map(|system| !system)
}

fn system_unsaid(key: &str) -> String {
    format!(
        "`{key}`: the definitions do not say whether it is a system field, which cannot be grouped"
    )
}

/// What a composite field given an object comes to (stage 2c): no part, the reference's own sentence, or one part for the plan.
enum Parts {
    Nothing,
    Answered,
    One,
}

fn composite_parts(
    key: &str,
    field: &FieldMetadata,
    parts: &Map<String, Value>,
    found: &mut Findings,
) -> Parts {
    let subs = composite_sub_fields(&field.field_type);
    let known = |name: &str| subs.iter().any(|sub| sub.name == name);
    let mut entries = parts.iter();
    match (entries.next(), entries.next()) {
        // `{amount: {}}` is no grouping at all (`validate.composite.noSub`)
        (None, _) => Parts::Nothing,
        (Some((part, value)), None) => {
            if !known(part) && value == &Value::Bool(true) {
                found.answer(
                    "composite_subfield_unsupported",
                    vec![("part", part.clone()), ("field", key.to_owned())],
                );
                Parts::Answered
            } else if known(part) && value == &Value::Bool(false) {
                found.answer(
                    "composite_subfield_must_be_true",
                    vec![("part", part.clone()), ("field", key.to_owned())],
                );
                Parts::Answered
            } else {
                Parts::One
            }
        }
        _ => {
            if parts
                .iter()
                .all(|(part, value)| known(part) && value == &Value::Bool(true))
            {
                found.answer("multiple_subfields", Vec::new());
            } else {
                found.refuse(
                    "dimension",
                    format!("`{key}` given several keys that are not all of its parts set to true (never recorded)"),
                );
            }
            Parts::Answered
        }
    }
}

/// A many-to-one relation given an object (stage 2c): the reference's sentences for a key that is no field of the target and for a
/// relation of the relation; a real sub-field needs a join and is refused by name, as is a relation given a Boolean (the reference
/// fails that one with a server fault, never copied).
fn relation_given(
    workspace: &WorkspaceMetadata,
    field: &FieldMetadata,
    key: &str,
    definition: &Value,
    found: &mut Findings,
) {
    let target = field
        .relation
        .as_ref()
        .filter(|relation| relation.relation_type == Some(RelationType::ManyToOne))
        .and_then(|relation| relation.target_object_id)
        .and_then(|id| workspace.object_by_id(id));
    let (Value::Object(parts), Some(target)) = (definition, target) else {
        found.refuse(
            "relation",
            format!("the relation `{key}` given {definition}: no recording shows the answer (the join column is served; a relation given true is a server fault in the reference)"),
        );
        return;
    };
    let named = target.name_singular.clone();
    let mut entries = parts.iter();
    match (entries.next(), entries.next()) {
        (None, _) => found.answer(
            "nested_field_not_found",
            vec![("field", "undefined".to_owned()), ("object", named)],
        ),
        (Some((sub, value)), None) => {
            match (target.field_by_name(sub), join_column(target, sub).is_some()) {
                (Some(inner), _) => {
                    let to_one_relation = inner.field_type == FieldType::Relation
                        && inner.relation.as_ref().is_some_and(|relation| {
                            relation.relation_type == Some(RelationType::ManyToOne)
                        });
                    // a nested field that cannot be grouped has a sentence of its own, checked before this one: refused by name below
                    if to_one_relation
                        && groupable(workspace, inner) == Some(true)
                        && matches!(value, Value::Object(_))
                    {
                        found.answer(
                            "relation_of_relation",
                            vec![("field", sub.clone()), ("object", named)],
                        );
                    } else {
                        found.refuse(
                            "relation",
                            format!("the field `{sub}` of the related `{named}` as a dimension of `{key}`: it needs a join"),
                        );
                    }
                }
                (None, true) => found.refuse(
                    "relation",
                    format!("the join column `{sub}` of the related `{named}` as a dimension of `{key}`: it needs a join"),
                ),
                (None, false) if value == &Value::Bool(true) => found.answer(
                    "nested_field_not_found",
                    vec![("field", sub.clone()), ("object", named)],
                ),
                (None, false) => found.refuse(
                    "relation",
                    format!("`{key}` given `{{{sub}: {value}}}`, which is no field of `{named}` (never recorded)"),
                ),
            }
        }
        _ => found.refuse(
            "relation",
            format!("the relation `{key}` given several keys (never recorded)"),
        ),
    }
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

/// `offsetForRecords` (rule 21): absent or null 0; a whole number from -1 up as it is; a number above 1 with a fraction acts as
/// its whole part (1.5 as 1); anything else never recorded - also a fraction whose whole part is 0 (0.5: stage 3 D, the recording
/// is of 1.5).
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
                if f >= 1.0 {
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
/// escaping in a sentence: then it names no view.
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
fn view_of(object: &ObjectMetadata, value: Option<&Value>, found: &mut Findings) {
    match value {
        None | Some(Value::Null) => {}
        Some(Value::String(text)) if surely_not_a_uuid(text) => {
            found.answer(
                "view_not_found",
                vec![
                    ("value", text.clone()),
                    ("object", object.name_singular.clone()),
                ],
            );
        }
        Some(other) => found.refuse(
            "view",
            format!("`viewId: {other}` (its effect with an ordinary filter is not observed)"),
        ),
    }
}

/// `orderByForRecords` with `edges` selected (rule 22): what the reference refuses is answered (an unknown key, `position` given a
/// word that is no direction); every other key is compiled by the list's own order (`order::compile_in`) and judged on its terms
/// by the plan (stage 2b: the kinds the list orders by, not through a relation).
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
            // compiled by the list's order below; its refusals are refusals by name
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
    plan_with(
        &NoZones,
        workspace,
        object,
        selection,
        arguments,
        default_limit,
    )
}

/// As [`plan`], with the zone table the date inputs are checked against (without one, a zone spelling is unsettled and refused by name).
pub fn plan_with(
    zones: &dyn ZoneRules,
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
    let dimensions = dimensions(workspace, object, get("groupBy"), zones, &mut found);
    let limit = limit_of(get("limit"), default_limit, &mut found);
    let offset = offset_of(get("offsetForRecords"), &mut found);
    view_of(object, get("viewId"), &mut found);
    let group_order = match (&dimensions, get("orderBy")) {
        (_, None | Some(Value::Null)) => Vec::new(),
        (_, Some(Value::Array(list))) if list.is_empty() => Vec::new(),
        (Some(d), Some(_)) if d.is_empty() => {
            found.refuse(
                "group-order",
                "an `orderBy` over no grouping (never recorded)",
            );
            Vec::new()
        }
        (Some(d), given) => match group_order::plan(object, d, given, &items, &mut found) {
            Ok(keys) => keys,
            Err(refusal) => {
                found.refused.push(refusal);
                Vec::new()
            }
        },
        (None, Some(_)) => {
            found.refuse(
                "group-order",
                "an `orderBy` over a grouping that is not served",
            );
            Vec::new()
        }
    };
    let wants_records = items.iter().any(|item| match item {
        GroupItem::Connection(plan) => plan.node_plan().is_some(),
        _ => false,
    });
    // no grouping is one group of every row; recorded with `totalCount` and `groupByDimensionValues` only
    if dimensions.as_ref().is_some_and(Vec::is_empty) {
        let plain = items.iter().all(|item| match item {
            GroupItem::Dimensions { .. } => true,
            GroupItem::Connection(plan) => plan
                .items
                .iter()
                .all(|conn| matches!(conn, ConnItem::TotalCount { .. })),
            GroupItem::Metric { .. } => false,
        });
        if !plain {
            found.refuse(
                "dimensions",
                "no grouping with anything but `totalCount` and `groupByDimensionValues` selected (never recorded)",
            );
        }
    }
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
    let Some(dimensions) = dimensions else {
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
                text: TextOrder::Collate,
            },
        )
        .map_err(|refusal| unserved("records-order", refusal.0))?;
        (terms, client_keys)
    } else {
        (Vec::new(), 0)
    };
    // the kinds a record can be ranked by in Rust from its own stored value, as the list orders them (text by the collation); an
    // ordering through a relation needs the related record's value, which the one read does not hold
    for term in &records_order {
        let rankable = matches!(
            term.leaf.kind,
            LeafKind::Number
                | LeafKind::Uuid
                | LeafKind::Boolean
                | LeafKind::DateTime
                | LeafKind::Text
        );
        if term.via.is_some() || !rankable {
            return Err(unserved(
                "records-order",
                format!(
                    "ordering the records by `{}` (through a relation, or of a kind the list does not order by)",
                    term.leaf.display
                ),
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
        dimensions,
        items,
        limit,
        offset,
        group_order,
        filter: get("filter").filter(|v| !v.is_null()).cloned(),
        records_order,
        client_keys,
    })))
}

// ---- grouping, aggregates, ranking, the window --------------------------------------------------------------------------------------

/// One group of the answer, before shaping.
#[derive(Debug, Clone)]
pub struct Group {
    /// The dimension values as the reference gives them (decision 7), one per grouping entry, in the order given.
    pub values: Vec<Value>,
    /// The number of rows of the group.
    pub total: u64,
    /// The selected aggregates, by the key they answer under.
    pub metrics: HashMap<String, Value>,
    pub rows: Vec<Data>,
}

/// A dimension value as the key of its group: a number by its double (a stored 5 and 5.0 are one group).
fn bucket_key(value: &Value) -> String {
    match value {
        Value::Number(n) => n
            .as_f64()
            .map_or_else(|| value.to_string(), |f| format!("n{f}")),
        other => other.to_string(),
    }
}

/// The rows of the one read, grouped, the aggregates of every group made, the groups ordered by `orderBy` (rule 15; with none, by
/// our own order - the null group first, then by the value: not contract) and cut to `limit`. The cut is served only where the order
/// decides it (decision 3): with no `orderBy` which groups the reference keeps is not a function of the rows, and with one it is
/// not where the groups at the cut are tied.
pub fn group_rows(plan: &GroupByPlan, rows: Vec<Data>) -> Result<Vec<Group>, Unsupported> {
    let mut index: HashMap<String, usize> = HashMap::new();
    let mut buckets: Vec<(String, Vec<Value>, Vec<Data>)> = Vec::new();
    for row in rows {
        let mut values = Vec::with_capacity(plan.dimensions.len());
        for dimension in &plan.dimensions {
            values.push(dimension_value(dimension, &row)?);
        }
        let key = values
            .iter()
            .map(bucket_key)
            .collect::<Vec<_>>()
            .join("\u{1f}");
        match index.get(&key) {
            Some(&at) => {
                if let Some(bucket) = buckets.get_mut(at) {
                    bucket.2.push(row);
                }
            }
            None => {
                index.insert(key.clone(), buckets.len());
                buckets.push((key, values, vec![row]));
            }
        }
    }
    if plan.dimensions.is_empty() && buckets.is_empty() {
        return Err(unserved(
            "dimensions",
            "no grouping and no row matches: whether the reference answers the one group with a count of 0 or none was never recorded",
        ));
    }
    if plan.group_order.is_empty() && buckets.len() as u64 > plan.limit {
        return Err(unserved(
            "cut",
            format!(
                "{} groups and `limit` {}, with no `orderBy`: which groups the reference keeps is not a function of the rows (decision 3)",
                buckets.len(),
                plan.limit
            ),
        ));
    }
    let mut made: Vec<(String, Vec<group_order::Sortable>, Group)> =
        Vec::with_capacity(buckets.len());
    for (key, values, rows) in buckets {
        let total = rows.len() as u64;
        let mut metrics = HashMap::new();
        for (name, metric) in plan.metrics() {
            metrics.insert(name.to_owned(), metric_value(metric, &rows)?);
        }
        let mut sorts = Vec::with_capacity(plan.group_order.len());
        for order in &plan.group_order {
            sorts.push(match &order.source {
                OrderSource::Dimension(at) => {
                    let (Some(dimension), Some(value)) =
                        (plan.dimensions.get(*at), values.get(*at))
                    else {
                        return Err(unserved("group-order", "an order key of no dimension"));
                    };
                    group_order::sortable_dimension(&dimension.kind, value)?
                }
                OrderSource::Metric { key: None, .. } => {
                    group_order::Sortable::Number(total as f64)
                }
                OrderSource::Metric {
                    key: Some(name),
                    metric,
                } => match metrics.get(name) {
                    Some(value) => group_order::sortable_metric(value)?,
                    None => group_order::sortable_metric(&metric_value(metric, &rows)?)?,
                },
            });
        }
        made.push((
            key,
            sorts,
            Group {
                values,
                total,
                metrics,
                rows,
            },
        ));
    }
    made.sort_by(|a, b| {
        group_order::compare_all(&plan.group_order, &a.1, &b.1).then_with(|| {
            // our own order, not contract: slot by slot the null first, then by the key
            a.2.values
                .iter()
                .zip(b.2.values.iter())
                .map(|(x, y)| y.is_null().cmp(&x.is_null()))
                .find(|ordering| *ordering != Ordering::Equal)
                .unwrap_or(Ordering::Equal)
                .then_with(|| a.0.cmp(&b.0))
        })
    });
    if made.len() as u64 > plan.limit {
        let cut = plan.limit as usize;
        if let (Some(before), Some(after)) =
            (cut.checked_sub(1).and_then(|i| made.get(i)), made.get(cut))
        {
            if group_order::compare_all(&plan.group_order, &before.1, &after.1) == Ordering::Equal {
                return Err(unserved(
                    "cut",
                    format!(
                        "the groups at the cut (rank {cut} of {}) are not told apart by `orderBy`: which of them the reference keeps is not a function of the rows (decision 3)",
                        made.len()
                    ),
                ));
            }
        }
        made.truncate(cut);
    }
    Ok(made.into_iter().map(|(_, _, group)| group).collect())
}

/// The value at `path` below a row, or null.
pub(super) fn at<'a>(row: &'a Data, path: &[String]) -> Option<&'a Value> {
    let (first, rest) = path.split_first()?;
    let mut value = row.get(first)?;
    for segment in rest {
        value = value.get(segment)?;
    }
    Some(value)
}

/// One stored value of an ordering term, made to be compared (decision 4): the kinds the list orders by, each as the list orders it
/// (a text by the reference's collation, `crm-collate`, as `order::sort_by_text` does; an empty text is the lowest text and is not
/// null; a UUID and an instant by their fixed-width text).
#[derive(Debug, Clone, PartialEq)]
enum RankKey {
    Null,
    Int(i64),
    Float(f64),
    Collated(Vec<u8>),
    Bool(bool),
    Plain(String),
}

fn rank_key(kind: LeafKind, value: Option<&Value>) -> Result<RankKey, Unsupported> {
    let Some(value) = value.filter(|v| !v.is_null()) else {
        return Ok(RankKey::Null);
    };
    match (kind, value) {
        (LeafKind::Number, Value::Number(n)) => match n.as_i64() {
            Some(whole) => Ok(RankKey::Int(whole)),
            None => n
                .as_f64()
                .map(RankKey::Float)
                .ok_or_else(|| unserved("value", "a number that does not compare")),
        },
        (LeafKind::Uuid | LeafKind::DateTime, Value::String(text)) => {
            Ok(RankKey::Plain(text.clone()))
        }
        (LeafKind::Boolean, Value::Bool(b)) => Ok(RankKey::Bool(*b)),
        (LeafKind::Text, Value::String(text)) => crm_collate::sort_key(text)
            .map(RankKey::Collated)
            .map_err(|why| {
                unserved(
                    "value",
                    format!("a text that the collation does not cover: {why}"),
                )
            }),
        _ => Err(unserved(
            "value",
            format!("an ordering value that is not of its kind ({value})"),
        )),
    }
}

/// Two non-null keys of one kind, ascending.
fn compare_ranks(a: &RankKey, b: &RankKey) -> Ordering {
    match (a, b) {
        (RankKey::Int(x), RankKey::Int(y)) => x.cmp(y),
        (RankKey::Int(x), RankKey::Float(y)) => {
            (*x as f64).partial_cmp(y).unwrap_or(Ordering::Equal)
        }
        (RankKey::Float(x), RankKey::Int(y)) => {
            x.partial_cmp(&(*y as f64)).unwrap_or(Ordering::Equal)
        }
        (RankKey::Float(x), RankKey::Float(y)) => x.partial_cmp(y).unwrap_or(Ordering::Equal),
        (RankKey::Collated(x), RankKey::Collated(y)) => x.cmp(y),
        (RankKey::Bool(x), RankKey::Bool(y)) => x.cmp(y),
        (RankKey::Plain(x), RankKey::Plain(y)) => x.cmp(y),
        _ => Ordering::Equal,
    }
}

/// The keys of a row for every term.
fn rank_keys(terms: &[Term], row: &Data) -> Result<Vec<RankKey>, Unsupported> {
    terms
        .iter()
        .map(|term| rank_key(term.leaf.kind, at(row, &term.leaf.path)))
        .collect()
}

/// `a` against `b` by the terms in turn: each in its direction, with the null placement its word says.
fn compare_ranked(terms: &[Term], a: &[RankKey], b: &[RankKey]) -> Ordering {
    for (term, (x, y)) in terms.iter().zip(a.iter().zip(b.iter())) {
        let ordering = match (x, y) {
            (RankKey::Null, RankKey::Null) => Ordering::Equal,
            (RankKey::Null, _) => {
                if term.direction.nulls_first() {
                    Ordering::Less
                } else {
                    Ordering::Greater
                }
            }
            (_, RankKey::Null) => {
                if term.direction.nulls_first() {
                    Ordering::Greater
                } else {
                    Ordering::Less
                }
            }
            (x, y) => {
                let ascending = compare_ranks(x, y);
                if term.direction.ascending() {
                    ascending
                } else {
                    ascending.reverse()
                }
            }
        };
        if ordering != Ordering::Equal {
            return ordering;
        }
    }
    Ordering::Equal
}

/// The records of a group's page (decision 4, rule 21): the rows ranked by the plan's ordering, ranks `offset + 1 .. offset + 10`.
/// When the group has records outside the window, the client's keys must tell the rows apart at each edge of the window; if they
/// do not (or the client gave none), which records the reference shows is not a function of the rows: refused (decision 3).
pub fn window(plan: &GroupByPlan, rows: Vec<Data>) -> Result<Vec<Data>, Unsupported> {
    let mut keyed: Vec<(Vec<RankKey>, Data)> = Vec::with_capacity(rows.len());
    for row in rows {
        keyed.push((rank_keys(&plan.records_order, &row)?, row));
    }
    keyed.sort_by(|(a, _), (b, _)| compare_ranked(&plan.records_order, a, b));
    let n = keyed.len() as i64;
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
        let (Some(before), Some(after)) =
            (keyed.get((edge - 1) as usize), keyed.get(edge as usize))
        else {
            continue;
        };
        if compare_ranked(client, &before.0, &after.0) == Ordering::Equal {
            return Err(unserved(
                "cut",
                format!(
                    "the records of a group at the edge of the window (rank {edge}) are not told apart by `orderByForRecords`: which the reference shows is not a function of the rows (decision 3)"
                ),
            ));
        }
    }
    Ok(keyed
        .into_iter()
        .skip(start as usize)
        .take((end - start) as usize)
        .map(|(_, row)| row)
        .collect())
}

/// One group, shaped as selected: its dimension values, sums, `totalCount`, records (`page`, with the list's cursors) and
/// `pageInfo` (both booleans false, rule 25; null cursors when `edges` are not selected, as recorded).
pub fn shape_group(
    workspace: &WorkspaceMetadata,
    plan: &GroupByPlan,
    values: &[Value],
    total: u64,
    metrics: &HashMap<String, Value>,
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
                out.insert(key.clone(), Value::Array(values.to_vec()));
            }
            GroupItem::Metric { key, .. } => {
                let v = metrics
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
