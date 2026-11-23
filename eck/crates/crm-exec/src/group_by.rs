//! A group-by root field (`<plural>GroupBy`), WP-070 stage 1: the executor's part. The pure part - the plan, the grouping, the
//! aggregates, the ranking, the window, the shape of a group - is `crm_core::group_by`.
//!
//! **One read of the object's table per request** (decision 2): a single statement reads the stored document of every row the
//! filter matches - the id, the grouping value, the summed values, the keys of the ordering and everything the node plan reads -
//! and everything else is made in Rust from that one result. The relations of the records are loaded by the list's own loader,
//! in reads of their own, exactly as for a list; a join column's targets are checked in one read of the target's table.
//! Capacity: at most `text_scan_max` matching rows (the list's text-order cap) and [`GROUP_BY_BYTES_MAX`] bytes of documents;
//! beyond either the request is refused by name, after a read the caller was allowed.
//!
//! Permissions (decision 11): the access is built from the compiled plan before the first store call; a group-by is
//! `OpKind::Aggregate`.

use std::collections::{HashMap, HashSet};

use crm_core::document::Data;
use crm_core::filter;
use crm_core::group_by::{self, DimensionKind, GroupByPlan, Planned};
use crm_core::metadata::ObjectMetadata;
use crm_core::select::{PageRow, Related};
use crm_core::{Binds, Rejection, Unsupported};
use crm_perm::Access;
use crm_store::{object_source, table_of, Bindings, StoreError};
use graphql_parser::query::Field;
use serde_json::Value;

use crate::{compile_filter, cursor_of, data_of, rows_of, Arguments, ExecError, Executor, Root};

/// The most bytes of stored documents one group-by holds in memory (decision 2's stated budget of projected bytes).
pub const GROUP_BY_BYTES_MAX: usize = 64 * 1024 * 1024;

/// A group-by root field, compiled; no store call made it.
pub(crate) struct GroupPlan<'w> {
    pub(crate) object: &'w ObjectMetadata,
    pub(crate) planned: Planned,
    pub(crate) binds: Binds,
    pub(crate) filtered: filter::Compiled,
    pub(crate) rejection: Option<Rejection>,
    pub(crate) access: Option<Access>,
}

/// One group after the one read: its dimension value, its count, its sums and the records of its page.
struct Made {
    value: Value,
    total: u64,
    sums: HashMap<String, Value>,
    page: Vec<Data>,
}

fn unsupported<T>(error: Unsupported) -> Result<T, ExecError> {
    Err(ExecError::Unsupported(error.0))
}

impl Executor<'_> {
    pub(crate) fn prepare_group_by<'w>(
        &'w self,
        object: &'w ObjectMetadata,
        field: &Field<'static, String>,
        arguments: &Arguments,
    ) -> Result<GroupPlan<'w>, ExecError> {
        let default_limit = crm_port::query_constants::DEFAULT_NUMBER_OF_GROUPS_LIMIT as u64;
        let planned = group_by::plan(
            self.workspace,
            object,
            &field.selection_set,
            &arguments.0,
            default_limit,
        )?;
        let filter_value = arguments.get("filter");
        if let Some(value) = filter_value {
            self.guard_arguments(object, value)?;
        }
        let mut binds = Binds::new();
        let (filtered, rejection) = compile_filter(object, filter_value, &mut binds)?;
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
            });
        }
        let Planned::Plan(plan) = &planned else {
            return unsupported(group_by::unserved("dimension", "no plan"));
        };
        self.guard_key(object, &plan.dimension.key)?;
        for (_, sum) in plan.sums() {
            if let Some(key) = sum.path.first() {
                self.guard_key(object, key)?;
            }
        }
        for term in &plan.records_order {
            if let Some(key) = term.leaf.path.first() {
                self.guard_key(object, key)?;
            }
        }
        if let Some(node) = plan.node_plan() {
            self.guard_node(node)?;
        }
        if let DimensionKind::ForeignKey { target } = plan.dimension.kind {
            let Some(target) = self.workspace.object_by_id(target) else {
                return Err(ExecError::Unsupported(
                    "an object that is not in the workspace's definitions".into(),
                ));
            };
            if let Some(why) = self.options.viewer_scope_refusal(target) {
                return unsupported(group_by::unserved(
                    "relation",
                    format!("the join column `{}`: {why}", plan.dimension.key),
                ));
            }
            if !self.options.served.contains(&target.id) {
                return unsupported(group_by::unserved(
                    "relation",
                    format!(
                        "the join column `{}`: records of `{}` are not served natively, so its targets cannot be checked",
                        plan.dimension.key, target.name_singular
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
        } = prepared;
        let plan = match planned {
            Planned::Answer(entry) => return Ok(Root::Answer(entry)),
            Planned::Plan(plan) => plan,
        };
        if let Some(rejection) = rejection {
            return Ok(Root::Rejected(rejection));
        }

        // the one read of the object's table
        let (source, source_bindings) = object_source(object.id);
        let mut bindings: Bindings = binds.into_map();
        bindings.extend(source_bindings);
        let cap = self.options.text_scan_max;
        bindings.insert("crm_group_cap".into(), Value::from(cap.saturating_add(1)));
        let statement = format!(
            "SELECT data FROM {source} WHERE {} LIMIT $crm_group_cap;",
            filtered.condition
        );
        let results = self.store.read(&statement, bindings).await?;
        let read = rows_of(&results, 0)?;
        if read.len() as u64 > cap {
            return unsupported(group_by::unserved(
                "capacity",
                format!(
                    "more than {cap} records of `{}` match: a group-by holds at most that many",
                    object.name_plural
                ),
            ));
        }
        let mut rows: Vec<Data> = Vec::with_capacity(read.len());
        let mut bytes = 0usize;
        for row in read {
            let data = data_of(row)?;
            bytes = bytes.saturating_add(serde_json::to_string(&data).map_or(0, |text| text.len()));
            rows.push(data);
        }
        if bytes > GROUP_BY_BYTES_MAX {
            return unsupported(group_by::unserved(
                "capacity",
                format!(
                    "the matching records of `{}` hold {bytes} bytes: a group-by holds at most {GROUP_BY_BYTES_MAX}",
                    object.name_plural
                ),
            ));
        }

        let groups = group_by::group_rows(&plan, rows)?;
        if let DimensionKind::ForeignKey { target } = plan.dimension.kind {
            let values: Vec<String> = groups
                .iter()
                .filter_map(|group| group.value.as_str().map(str::to_owned))
                .collect();
            self.check_targets(&plan, target, values).await?;
        }

        // per group: the count, the sums, the window
        let mut made: Vec<Made> = Vec::with_capacity(groups.len());
        for group in groups {
            let total = group.rows.len() as u64;
            let mut sums = HashMap::new();
            for (key, of) in plan.sums() {
                sums.insert(key.to_owned(), group_by::sum(&group.rows, of)?);
            }
            let page = if plan.wants_records() {
                group_by::window(&plan, group.rows)?
            } else {
                Vec::new()
            };
            made.push(Made {
                value: group.value,
                total,
                sums,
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

        let mut answer = Vec::with_capacity(made.len());
        for Made {
            value,
            total,
            sums,
            page,
        } in made
        {
            let mut rows = Vec::with_capacity(page.len());
            for stored in page {
                let cursor = cursor_of(&plan.records_order, &stored)?;
                rows.push(PageRow { stored, cursor });
            }
            match group_by::shape_group(self.workspace, &plan, &value, total, &sums, rows, &related)
            {
                Ok(shaped) => answer.push(shaped),
                Err(Unsupported(_, Some(rejection))) => return Ok(Root::Rejected(rejection)),
                Err(other) => return Err(other.into()),
            }
        }
        Ok(Root::Value(Value::Array(answer)))
    }

    /// Every non-null join column value of the answer must name a live record of the target (one read of the target's table):
    /// what the reference's join groups a missing or soft-deleted target under is not recorded.
    async fn check_targets(
        &self,
        plan: &GroupByPlan,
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
                    plan.dimension.key
                ),
            ));
        }
        Ok(())
    }
}
