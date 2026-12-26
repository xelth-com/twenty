//! A group-by root field (`<plural>GroupBy`), WP-070 stage 1: the executor's part. The pure part - the plan, the grouping, the
//! aggregates, the ranking, the window, the shape of a group - is `crm_core::group_by`.
//!
//! **One read of the object's table per request** (decision 2): a single statement reads, of every row the filter matches, only
//! the keys the answer needs - the id, the grouping value, the values the aggregates read, the keys of the ordering and everything
//! the node plan reads (stage 1b item 9: a projection, not the whole document) - and everything else is made in Rust from that one result. The
//! relations of the records are loaded by the list's own loader, in reads of their own, exactly as for a list; a join column's
//! targets are checked in one read of the target's table.
//! Capacity: at most `text_scan_max` matching rows (the list's text-order cap) and `Options::group_by_bytes_max`
//! ([`GROUP_BY_BYTES_MAX`]) bytes of the projected values, counted as the rows are taken; beyond either the request is refused by
//! name, after a read the caller was allowed.
//!
//! **No answer contradicts itself** (stage 1b item 8): when the dimension is a join column and the node selects that relation, the
//! node's key and relation must agree with the group's value. A target that changed between the one read and the relation reads
//! would null the node's key while the group still names it: the executor then asks once more from the start, and on a second
//! contradiction refuses by name.
//!
//! Permissions (decision 11): the access is built from the compiled plan before the first store call; a group-by is
//! `OpKind::Aggregate`.

use std::collections::{HashMap, HashSet};

use crm_core::document::Data;
use crm_core::filter;
use crm_core::group_by::{self, DimensionKind, GroupByPlan, Planned};
use crm_core::metadata::ObjectMetadata;
use crm_core::select::{NodeItem, PageRow, Related};
use crm_core::{Binds, Rejection, Unsupported};
use crm_perm::Access;
use crm_store::{object_source, table_of, Bindings, StoreError};
use graphql_parser::query::Field;
use serde_json::Value;

use crate::zones::ReferenceZones;
use crate::{compile_filter, cursor_of, rows_of, Arguments, ExecError, Executor, Root};

/// The most bytes of stored documents one group-by holds in memory (decision 2's stated budget of projected bytes).
pub const GROUP_BY_BYTES_MAX: usize = 64 * 1024 * 1024;

/// How one try ended.
enum Attempt {
    Answered(Root),
    /// The relation reads disagreed with the one read of the object's table (item 8).
    Contradicted,
}

/// A group-by root field, compiled; no store call made it.
pub(crate) struct GroupPlan<'w> {
    pub(crate) object: &'w ObjectMetadata,
    pub(crate) planned: Planned,
    pub(crate) binds: Binds,
    pub(crate) filtered: filter::Compiled,
    pub(crate) rejection: Option<Rejection>,
    pub(crate) access: Option<Access>,
    /// False for an object whose records this engine does not serve: only a permission refusal can answer it.
    pub(crate) served: bool,
}

/// One group after the one read: its dimension values, its count, its aggregates and the records of its page.
struct Made {
    values: Vec<Value>,
    total: u64,
    metrics: HashMap<String, Value>,
    page: Vec<Data>,
}

fn unsupported<T>(error: Unsupported) -> Result<T, ExecError> {
    Err(ExecError::Unsupported(error.0))
}

/// The bytes a value takes in its JSON text, estimated without making the text.
fn bytes_of(value: &Value) -> usize {
    match value {
        Value::Null => 4,
        Value::Bool(_) => 5,
        Value::Number(_) => 20,
        Value::String(text) => text.len() + 2,
        Value::Array(items) => items.iter().map(|item| bytes_of(item) + 1).sum::<usize>() + 2,
        Value::Object(map) => {
            map.iter()
                .map(|(key, item)| key.len() + 4 + bytes_of(item))
                .sum::<usize>()
                + 2
        }
    }
}

/// The select list of the one read (item 9): the stored keys the answer reads, and nothing else - the record id, the grouping value,
/// the summed values, the keys the records are ranked by, and the keys the node plan reads (a join column for a relation, the stored
/// key of a value). A key that is not a plain name is refused rather than quoted.
fn projection(plan: &GroupByPlan) -> Result<String, ExecError> {
    let mut keys: Vec<String> = vec!["id".into()];
    keys.extend(plan.stored_keys());
    if plan.wants_records() {
        for term in &plan.records_order {
            keys.extend(term.leaf.path.first().cloned());
        }
        if let Some(node) = plan.node_plan() {
            for item in &node.items {
                match item {
                    NodeItem::Value { stored_key, .. }
                    | NodeItem::Composite { stored_key, .. }
                    | NodeItem::Files { stored_key, .. } => keys.push(stored_key.clone()),
                    NodeItem::Relation { join_key, .. } => keys.push(join_key.clone()),
                    NodeItem::Typename { .. } | NodeItem::Null { .. } | NodeItem::ToMany(_) => {}
                }
            }
        }
    }
    keys.sort();
    keys.dedup();
    let plain =
        |key: &str| !key.is_empty() && key.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
    if let Some(key) = keys.iter().find(|key| !plain(key)) {
        return unsupported(group_by::unserved(
            "selection",
            format!("the stored key `{key}` cannot be projected"),
        ));
    }
    Ok(keys
        .iter()
        .map(|key| format!("data.`{key}` AS `{key}`"))
        .collect::<Vec<_>>()
        .join(", "))
}

/// Whether the answer would contradict itself (item 8): a group of a join column whose node selects that relation, and a record of
/// its page whose key is not the group's value or whose target, as the relation read found it, is missing or soft-deleted - the shape
/// would null the key (or the relation) while the group still names the target.
fn contradicts(plan: &GroupByPlan, made: &[Made], related: &Related) -> bool {
    let Some(node) = plan.node_plan() else {
        return false;
    };
    for (at, dimension) in plan.dimensions.iter().enumerate() {
        if !matches!(dimension.kind, DimensionKind::ForeignKey { .. }) {
            continue;
        }
        for item in &node.items {
            let NodeItem::Relation {
                join_key, target, ..
            } = item
            else {
                continue;
            };
            if *join_key != dimension.key {
                continue;
            }
            for group in made {
                let Some(id) = group.values.get(at).and_then(Value::as_str) else {
                    continue;
                };
                for stored in &group.page {
                    if stored.get(join_key).and_then(Value::as_str) != Some(id) {
                        return true;
                    }
                    let live = related
                        .get(target.object_id, id)
                        .is_some_and(|data| data.get("deletedAt").is_none_or(Value::is_null));
                    if !live {
                        return true;
                    }
                }
            }
        }
    }
    false
}

impl Executor<'_> {
    pub(crate) fn prepare_group_by<'w>(
        &'w self,
        object: &'w ObjectMetadata,
        field: &Field<'static, String>,
        arguments: &Arguments,
        served: bool,
    ) -> Result<GroupPlan<'w>, ExecError> {
        let default_limit = crm_port::query_constants::DEFAULT_NUMBER_OF_GROUPS_LIMIT as u64;
        let planned = group_by::plan_with(
            &ReferenceZones,
            self.workspace,
            object,
            &field.selection_set,
            &arguments.0,
            default_limit,
        )?;
        if !served && !matches!(planned, Planned::Plan(_)) {
            // the reference's validation answer beside a denial: which comes first was never recorded
            return unsupported(Unsupported::new(format!(
                "records of `{}` are not served natively",
                object.name_singular
            )));
        }
        let filter_value = arguments.get("filter");
        if let Some(value) = filter_value {
            self.guard_arguments(object, value)?;
        }
        let mut binds = Binds::new();
        let (filtered, rejection) = match compile_filter(object, filter_value, &mut binds) {
            Ok(compiled) => compiled,
            // a filter the compiler refuses by name may be one the reference answers with its own sentence (stage 2c)
            Err(ExecError::Unsupported(why)) => {
                match group_by::filter_rejection(
                    object,
                    filter_value,
                    &Unsupported::new(why.clone()),
                )? {
                    Some(rejection) => (
                        filter::Compiled {
                            condition: "false".into(),
                            names_deleted_at: true,
                            fields: Vec::new(),
                            related: Vec::new(),
                        },
                        Some(rejection),
                    ),
                    None => return Err(ExecError::Unsupported(why)),
                }
            }
            Err(other) => return Err(other),
        };
        if matches!(planned, Planned::Answer(_)) {
            if rejection.is_some() {
                return unsupported(group_by::unserved(
                    "validation-order",
                    "a refusal of the arguments and a rejected filter in one request: which the reference reports first was never recorded",
                ));
            }
            return Ok(GroupPlan {
                object,
                planned,
                binds,
                filtered,
                rejection,
                access: None,
                served,
            });
        }
        let Planned::Plan(plan) = &planned else {
            return unsupported(group_by::unserved("dimension", "no plan"));
        };
        for key in plan.stored_keys() {
            self.guard_key(object, &key)?;
        }
        for term in &plan.records_order {
            if let Some(key) = term.leaf.path.first() {
                self.guard_key(object, key)?;
            }
        }
        if let Some(node) = plan.node_plan() {
            self.guard_node(node)?;
        }
        for dimension in &plan.dimensions {
            let DimensionKind::ForeignKey { target } = dimension.kind else {
                continue;
            };
            let Some(target) = self.workspace.object_by_id(target) else {
                return Err(ExecError::Unsupported(
                    "an object that is not in the workspace's definitions".into(),
                ));
            };
            if let Some(why) = self.options.viewer_scope_refusal(target) {
                return unsupported(group_by::unserved(
                    "relation",
                    format!("the join column `{}`: {why}", dimension.key),
                ));
            }
            if !self.options.served.contains(&target.id) {
                return unsupported(group_by::unserved(
                    "relation",
                    format!(
                        "the join column `{}`: records of `{}` are not served natively, so its targets cannot be checked",
                        dimension.key, target.name_singular
                    ),
                ));
            }
        }
        let access = match self.gate {
            None => None,
            Some(_) => Some(self.group_access(object, plan, filter_value, &filtered.fields)?),
        };
        Ok(GroupPlan {
            object,
            planned,
            binds,
            filtered,
            rejection,
            access,
            served,
        })
    }

    pub(crate) async fn run_group_by(&self, prepared: GroupPlan<'_>) -> Result<Root, ExecError> {
        let GroupPlan {
            object,
            planned,
            binds,
            filtered,
            rejection,
            access: _,
            served,
        } = prepared;
        if !served {
            return unsupported(Unsupported::new(format!(
                "records of `{}` are not served natively",
                object.name_singular
            )));
        }
        let plan = match planned {
            Planned::Answer(entry) => return Ok(Root::Answer(entry)),
            Planned::Plan(plan) => plan,
        };
        if let Some(rejection) = rejection {
            return Ok(Root::Rejected(rejection));
        }
        // item 11: grouping by a join column tells which targets exist, so the caller must be allowed to read the target's object;
        // asked before the first store call
        for dimension in &plan.dimensions {
            if let DimensionKind::ForeignKey { target } = dimension.kind {
                self.require_target_readable(target, &dimension.key)?;
            }
        }
        let base: Bindings = binds.into_map();
        // item 8: an answer that would contradict itself is asked for once more from the start; a second contradiction is refused
        for _ in 0..2 {
            match self.attempt(object, &plan, &filtered, &base).await? {
                Attempt::Answered(root) => return Ok(root),
                Attempt::Contradicted => {}
            }
        }
        unsupported(group_by::unserved(
            "consistency",
            format!(
                "the records of `{}` and the records they point at changed between the reads, twice: the answer would contradict itself",
                object.name_plural
            ),
        ))
    }

    /// One try: the one read of the object's table, the grouping, the sums, the window, the relations of the page, the shape.
    async fn attempt(
        &self,
        object: &ObjectMetadata,
        plan: &GroupByPlan,
        filtered: &filter::Compiled,
        base: &Bindings,
    ) -> Result<Attempt, ExecError> {
        // the one read of the object's table: a projection of the keys the answer needs
        let (source, source_bindings) = object_source(object.id);
        let mut bindings: Bindings = base.clone();
        bindings.extend(source_bindings);
        let cap = self.options.text_scan_max;
        bindings.insert("crm_group_cap".into(), Value::from(cap.saturating_add(1)));
        let statement = format!(
            "SELECT {} FROM {source} WHERE {} LIMIT $crm_group_cap;",
            projection(plan)?,
            filtered.condition
        );
        let mut results = self.store.read(&statement, bindings).await?;
        let Some(Value::Array(read)) = (!results.is_empty()).then(|| results.swap_remove(0)) else {
            return Err(ExecError::Store(StoreError::Unavailable(
                "statement 0 did not answer a list".into(),
            )));
        };
        if read.len() as u64 > cap {
            return unsupported(group_by::unserved(
                "capacity",
                format!(
                    "more than {cap} records of `{}` match: a group-by holds at most that many",
                    object.name_plural
                ),
            ));
        }
        // the byte budget is checked as the rows are taken: past it the rest is dropped unread
        let max = self.options.group_by_bytes_max;
        let mut rows: Vec<Data> = Vec::with_capacity(read.len());
        let mut bytes = 0usize;
        for row in read {
            bytes = bytes.saturating_add(bytes_of(&row));
            if bytes > max {
                return unsupported(group_by::unserved(
                    "capacity",
                    format!(
                        "the matching records of `{}` hold more than {max} bytes of the values a group-by reads",
                        object.name_plural
                    ),
                ));
            }
            let Value::Object(data) = row else {
                return Err(ExecError::Store(StoreError::Unavailable(
                    "a row that is not an object".into(),
                )));
            };
            rows.push(data);
        }

        let groups = group_by::group_rows(plan, rows)?;
        for (at, dimension) in plan.dimensions.iter().enumerate() {
            if let DimensionKind::ForeignKey { target } = dimension.kind {
                let values: Vec<String> = groups
                    .iter()
                    .filter_map(|group| group.values.get(at).and_then(Value::as_str))
                    .map(str::to_owned)
                    .collect::<HashSet<String>>()
                    .into_iter()
                    .collect();
                self.check_targets(&dimension.key, target, values).await?;
            }
        }

        // per group: the window of its records (the count and the aggregates were made with the groups)
        let mut made: Vec<Made> = Vec::with_capacity(groups.len());
        for group in groups {
            let page = if plan.wants_records() {
                group_by::window(plan, group.rows)?
            } else {
                Vec::new()
            };
            made.push(Made {
                values: group.values,
                total: group.total,
                metrics: group.metrics,
                page,
            });
        }

        // the relations of every record of every page, by the list's loader
        let mut related = Related::new();
        if let Some(node) = plan.node_plan() {
            let refs: Vec<&Data> = made.iter().flat_map(|group| group.page.iter()).collect();
            if !refs.is_empty() {
                self.load_around(node, &refs, &mut related).await?;
            }
        }
        if contradicts(plan, &made, &related) {
            return Ok(Attempt::Contradicted);
        }

        let mut answer = Vec::with_capacity(made.len());
        for Made {
            values,
            total,
            metrics,
            page,
        } in made
        {
            let mut rows = Vec::with_capacity(page.len());
            for stored in page {
                let cursor = cursor_of(&plan.records_order, &stored, None)?;
                rows.push(PageRow { stored, cursor });
            }
            match group_by::shape_group(
                self.workspace,
                plan,
                &values,
                total,
                &metrics,
                rows,
                &related,
            ) {
                Ok(shaped) => answer.push(shaped),
                Err(Unsupported(_, Some(rejection))) => {
                    return Ok(Attempt::Answered(Root::Rejected(rejection)))
                }
                Err(other) => return Err(other.into()),
            }
        }
        Ok(Attempt::Answered(Root::Value(Value::Array(answer))))
    }

    /// Every non-null join column value of the answer must name a live record of the target (one read of the target's table):
    /// what the reference's join groups a missing or soft-deleted target under is not recorded.
    async fn check_targets(
        &self,
        key: &str,
        target: uuid::Uuid,
        values: Vec<String>,
    ) -> Result<(), ExecError> {
        if values.is_empty() {
            return Ok(());
        }
        let mut bindings = Bindings::new();
        bindings.insert("crm_tt".into(), Value::from(table_of(target)));
        bindings.insert("crm_tids".into(), Value::from(values.clone()));
        bindings.insert("crm_tn".into(), Value::from(values.len() as u64 + 1));
        let results = self
            .store
            .read(
                "SELECT data.id AS id, data.deletedAt AS gone FROM type::table($crm_tt) WHERE data.id IN $crm_tids LIMIT $crm_tn;",
                bindings,
            )
            .await?;
        let mut live: HashSet<String> = HashSet::new();
        for row in rows_of(&results, 0)? {
            let Some(id) = row.get("id").and_then(Value::as_str) else {
                return Err(ExecError::Store(StoreError::Unavailable(
                    "a target row without an id".into(),
                )));
            };
            if !matches!(row.get("gone"), Some(gone) if !gone.is_null()) {
                live.insert(id.to_owned());
            }
        }
        if let Some(missing) = values.iter().find(|value| !live.contains(*value)) {
            return unsupported(group_by::unserved(
                "relation",
                format!(
                    "the join column `{}` holds `{missing}`, which names no live record: what the reference's join groups it under is not recorded",
                    key
                ),
            ));
        }
        Ok(())
    }
}
