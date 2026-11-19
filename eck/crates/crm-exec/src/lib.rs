//! `crm-exec`: runs a classified record operation against a [`Store`] and
//! returns the JSON answer (WP-036).
//!
//! The pure parts live in `crm-core` (`filter`, `order`, `select`); this
//! crate puts them together: it reads the arguments, compiles the statements,
//! runs them through [`Store::read`], loads the many-to-one relations of a
//! page with one further read per target object, and shapes the answer. It
//! never writes, and never forwards: what it cannot answer exactly it refuses
//! by name with [`ExecError::Unsupported`] (ARCHITECTURE D4).
//!
//! Every statement it sends has a `LIMIT`; every value is a binding; the table
//! name is bound by [`crm_store::object_source`]; the only names written into
//! statement text are stored keys checked by `crm_core::leaf`.

#![forbid(unsafe_code)]

mod phone;
mod write;

pub use phone::ProductionPhones;
pub use write::{instant_now, instant_of_micros, Caller, WriteSetup, MAX_ATTEMPTS};

use std::collections::{HashMap, HashSet};

use crm_core::aggregate::AggregateOp;
use crm_core::args::{to_json, variables_of};
use crm_core::classify::{Document, RecordOperation, RecordRequest};
use crm_core::cursor::{encode_cursor, CursorLeaf};
use crm_core::document::{datetime_to_shown, Data};
use crm_core::filter;
use crm_core::metadata::{ObjectMetadata, ResolverMethod, WorkspaceMetadata};
use crm_core::order::{self, OrderOptions, Term, TextOrder};
use crm_core::select::{
    plan_connection, plan_node, relation_ids, shape_connection, shape_node, NodeItem, NodePlan,
    PageData, PageRow, Related,
};
use crm_core::{Binds, Rejection, Unsupported};
use crm_store::{object_source, Bindings, Store, StoreError};
use graphql_parser::query::{Definition, Field, OperationDefinition, Selection};
use serde_json::{Map, Value};
use uuid::Uuid;

/// Upstream's `QUERY_MAX_RECORDS`: the page size when none is asked for, and
/// the most a page holds (a larger `first` is answered silently with 200).
pub const QUERY_MAX_RECORDS: u64 = 200;

/// The most distinct values `countUniqueValues` counts: the statement returns
/// one row per distinct value, bounded by this (plus one, to see the excess).
const DISTINCT_CAP: u64 = 50_000;

/// What a statement of a find-many read answers, in order.
enum Slot {
    Rows,
    Count,
    /// `countUniqueValues` of the aggregate at that index.
    Distinct(usize),
    /// `min` / `max` of the aggregate at that index.
    Extreme(usize),
}

/// What the executor serves.
#[derive(Debug, Clone)]
pub struct Options {
    /// The objects (by metadata id) answered from the store.
    pub served: HashSet<Uuid>,
    /// What an ordering by a text column does.
    pub text_order: TextOrder,
    /// Per object, the stored keys whose values the store does not hold
    /// truly (the importing key was shown the reference's placeholder for
    /// some records: the import mark's `withheld`). A request that selects,
    /// filters, orders or aggregates by one of them is refused by name.
    pub withheld: HashMap<Uuid, HashSet<String>>,
}

#[derive(Debug, thiserror::Error)]
pub enum ExecError {
    /// Not served: the message names what (the operator, the argument, the
    /// selected field). The gateway answers it with `eck_unsupported`.
    #[error("{0}")]
    Unsupported(String),
    /// The store failed; the request may be retried.
    #[error("the store failed: {0}")]
    Store(#[from] StoreError),
}

impl From<Unsupported> for ExecError {
    fn from(value: Unsupported) -> Self {
        ExecError::Unsupported(value.0)
    }
}

/// A compiled filter, or the error the reference rejects it with (the rest of
/// the request still has to be found servable before that error is answered).
fn compile_filter(
    object: &ObjectMetadata,
    filter_value: Option<&Value>,
    binds: &mut Binds,
) -> Result<(filter::Compiled, Option<Rejection>), ExecError> {
    match filter::compile(object, filter_value, binds) {
        Ok(compiled) => Ok((compiled, None)),
        Err(Unsupported(_, Some(rejection))) => Ok((
            filter::Compiled {
                condition: "false".into(),
                names_deleted_at: true,
            },
            Some(rejection),
        )),
        Err(other) => Err(other.into()),
    }
}

fn unsupported<T>(message: impl Into<String>) -> Result<T, ExecError> {
    Err(ExecError::Unsupported(message.into()))
}

/// The answer of a request: the value of `data`, and the errors that sit
/// beside it (GraphQL answers a failed root field with `null` and an error).
#[derive(Debug, Clone, PartialEq)]
pub struct Executed {
    pub data: Value,
    pub errors: Vec<Value>,
}

/// What one root field came to.
enum Root {
    Value(Value),
    /// A find-one that found nothing: the reference answers `null` and a
    /// NOT_FOUND error (observed, `eck/docs/notes/first-native-reads.md`).
    NotFound,
    /// The reference rejects the request with an error of its own that is
    /// known exactly (a malformed UUID in a filter): `null` and that error.
    Rejected(Rejection),
}

/// The error the reference answers a find-one with when the record is not
/// there (or is soft-deleted and the filter does not name `deletedAt`).
fn record_not_found() -> Value {
    serde_json::json!({
        "message": "Record not found",
        "extensions": {
            "subCode": "RECORD_NOT_FOUND",
            "userFriendlyMessage": "This record does not exist or has been deleted.",
            "code": "NOT_FOUND"
        }
    })
}

pub struct Executor<'a> {
    pub store: &'a dyn Store,
    pub workspace: &'a WorkspaceMetadata,
    pub options: &'a Options,
}

/// The arguments of a root field, JSON by name; a null counts as not given.
struct Arguments(Map<String, Value>);

impl Arguments {
    fn get(&self, name: &str) -> Option<&Value> {
        self.0.get(name).filter(|value| !value.is_null())
    }
}

impl Executor<'_> {
    /// Defines the table of every object of the workspace, so that a read of
    /// an object with no record yet is an empty answer, not an error.
    pub async fn ensure_objects(&self) -> Result<(), StoreError> {
        for object in self.workspace.objects() {
            self.store
                .ensure_object(self.workspace.workspace_id(), object.id)
                .await?;
        }
        Ok(())
    }

    /// Answers every root field of the request: `data` with its keys in
    /// document order, and the errors of the root fields that failed.
    pub async fn execute(
        &self,
        request: &RecordRequest,
        document: &Document,
        supplied_variables: &Map<String, Value>,
    ) -> Result<Executed, ExecError> {
        let variables = variables_of(document, request.definition_index, supplied_variables);
        let Some(Definition::Operation(operation)) =
            document.definitions.get(request.definition_index)
        else {
            return unsupported("the operation of the request is not in its document");
        };
        let selection_set = match operation {
            OperationDefinition::SelectionSet(set) => set,
            OperationDefinition::Query(query) => &query.selection_set,
            OperationDefinition::Mutation(_) | OperationDefinition::Subscription(_) => {
                return unsupported("a mutation or a subscription")
            }
        };
        let mut data = Map::new();
        let mut errors = Vec::new();
        for record_operation in &request.operations {
            let Some(Selection::Field(field)) =
                selection_set.items.get(record_operation.root_index)
            else {
                return unsupported("a root field that is not a field");
            };
            let value = match self.root_field(record_operation, field, &variables).await? {
                Root::Value(value) => value,
                Root::NotFound => {
                    errors.push(record_not_found());
                    Value::Null
                }
                Root::Rejected(rejection) => {
                    errors.push(rejection.to_json());
                    Value::Null
                }
            };
            data.insert(record_operation.response_key.clone(), value);
        }
        Ok(Executed {
            data: Value::Object(data),
            errors,
        })
    }

    async fn root_field(
        &self,
        operation: &RecordOperation,
        field: &Field<'static, String>,
        variables: &Map<String, Value>,
    ) -> Result<Root, ExecError> {
        let Some(object) = self.workspace.object_by_id(operation.object_id) else {
            return unsupported("an object that is not in the workspace's definitions");
        };
        if !self.options.served.contains(&object.id) {
            return unsupported(format!(
                "records of `{}` are not served natively",
                object.name_singular
            ));
        }
        let mut arguments = Arguments(Map::new());
        for (name, value) in &field.arguments {
            if let Some(value) = to_json(value, variables)? {
                arguments.0.insert(name.clone(), value);
            }
        }
        match operation.method {
            ResolverMethod::FindMany => self.find_many(object, field, &arguments).await,
            ResolverMethod::FindOne => self.find_one(object, field, &arguments).await,
            other => unsupported(format!(
                "the {other:?} operation on `{}`",
                object.name_singular
            )),
        }
    }

    async fn find_many(
        &self,
        object: &ObjectMetadata,
        field: &Field<'static, String>,
        arguments: &Arguments,
    ) -> Result<Root, ExecError> {
        for name in arguments.0.keys() {
            if !matches!(
                name.as_str(),
                "first" | "last" | "offset" | "before" | "after" | "filter" | "orderBy"
            ) {
                return unsupported(format!("the argument `{name}` of `{}`", object.name_plural));
            }
        }
        for name in ["last", "before", "after"] {
            if arguments.get(name).is_some() {
                return unsupported(format!(
                    "the argument `{name}` of `{}` (cursor pagination is not served)",
                    object.name_plural
                ));
            }
        }
        let page_size = match arguments.get("first") {
            None => QUERY_MAX_RECORDS,
            Some(first) => match first.as_u64() {
                Some(n) if n >= 1 => n.min(QUERY_MAX_RECORDS),
                _ => {
                    return unsupported(format!(
                        "`first: {first}` (only a whole number of 1 or more is served)"
                    ))
                }
            },
        };
        let offset = match arguments.get("offset") {
            None => 0,
            Some(offset) => match offset.as_u64() {
                Some(n) => n,
                None => {
                    return unsupported(format!(
                        "`offset: {offset}` (only a whole number of 0 or more is served)"
                    ))
                }
            },
        };

        let plan = plan_connection(self.workspace, object, &field.selection_set)?;
        if let Some(node) = plan.node_plan() {
            self.guard_node(node)?;
        }
        for (_, aggregate) in plan.aggregates() {
            let columns = aggregate.columns.iter().filter_map(|column| column.first());
            for key in columns {
                self.guard_key(object, key)?;
            }
        }
        for name in ["filter", "orderBy"] {
            if let Some(value) = arguments.get(name) {
                self.guard_arguments(object, value)?;
            }
        }
        let mut binds = Binds::new();
        let (filtered, rejection) = compile_filter(object, arguments.get("filter"), &mut binds)?;
        let terms = order::compile(
            object,
            arguments.get("orderBy"),
            &OrderOptions {
                text: self.options.text_order,
            },
        )?;
        let ordering = order::to_sql(&terms);
        if let Some(rejection) = rejection {
            return Ok(Root::Rejected(rejection));
        }

        let (source, source_bindings) = object_source(object.id);
        let mut bindings: Bindings = binds.into_map();
        bindings.extend(source_bindings);

        // The statements of the read, in the order of `slots`.
        let aggregates = plan.aggregates();
        let counted: Vec<usize> = aggregates
            .iter()
            .enumerate()
            .filter(|(_, (_, aggregate))| {
                matches!(
                    aggregate.op,
                    AggregateOp::CountEmpty
                        | AggregateOp::CountNotEmpty
                        | AggregateOp::PercentageEmpty
                        | AggregateOp::PercentageNotEmpty
                )
            })
            .map(|(index, _)| index)
            .collect();
        let needs_total = plan.wants_total_count()
            || !counted.is_empty()
            || aggregates
                .iter()
                .any(|(_, aggregate)| aggregate.op == AggregateOp::CountUniqueValues);
        let mut statements = String::new();
        let mut slots: Vec<Slot> = Vec::new();
        if plan.wants_rows() {
            bindings.insert("crm_limit".into(), Value::from(page_size + 1));
            bindings.insert("crm_offset".into(), Value::from(offset));
            statements.push_str(&format!(
                "SELECT data{} FROM {source} WHERE {} ORDER BY {} LIMIT $crm_limit START $crm_offset;\n",
                ordering.extra_columns, filtered.condition, ordering.order_by
            ));
            slots.push(Slot::Rows);
        }
        if needs_total {
            let mut columns = String::from("count() AS n");
            for (position, index) in counted.iter().enumerate() {
                columns.push_str(&format!(
                    ", count({}) AS a{position}",
                    aggregates[*index].1.non_empty_condition()
                ));
            }
            statements.push_str(&format!(
                "SELECT {columns} FROM {source} WHERE {} GROUP ALL LIMIT 1;\n",
                filtered.condition
            ));
            slots.push(Slot::Count);
        }
        for (index, (_, aggregate)) in aggregates.iter().enumerate() {
            match aggregate.op {
                AggregateOp::CountUniqueValues => {
                    let column = aggregate.single_column();
                    bindings.insert("crm_distinct_cap".into(), Value::from(DISTINCT_CAP + 1));
                    statements.push_str(&format!(
                        "SELECT {column} AS v FROM {source} WHERE {} AND {} GROUP BY v LIMIT $crm_distinct_cap;\n",
                        filtered.condition,
                        aggregate.non_empty_condition()
                    ));
                    slots.push(Slot::Distinct(index));
                }
                AggregateOp::Min | AggregateOp::Max => {
                    let column = aggregate.single_column();
                    let direction = if aggregate.op == AggregateOp::Min {
                        "ASC"
                    } else {
                        "DESC"
                    };
                    statements.push_str(&format!(
                        "SELECT {column} AS v FROM {source} WHERE {} AND {} ORDER BY {column} {direction} LIMIT 1;\n",
                        filtered.condition,
                        aggregate.non_empty_condition()
                    ));
                    slots.push(Slot::Extreme(index));
                }
                _ => {}
            }
        }
        let results = if statements.is_empty() {
            Vec::new()
        } else {
            self.store.read(&statements, bindings).await?
        };

        let mut stored_rows: Vec<Data> = Vec::new();
        let mut has_next_page = false;
        let mut total: Option<u64> = None;
        let mut non_empty: Vec<u64> = vec![0; counted.len()];
        let mut aggregate_values: HashMap<String, Value> = HashMap::new();
        for (index, slot) in slots.iter().enumerate() {
            match slot {
                Slot::Rows => {
                    for row in rows_of(&results, index)? {
                        stored_rows.push(data_of(row)?);
                    }
                    if stored_rows.len() as u64 > page_size {
                        has_next_page = true;
                        stored_rows.truncate(page_size as usize);
                    }
                }
                Slot::Count => {
                    let rows = rows_of(&results, index)?;
                    total = Some(match rows.first() {
                        None => 0,
                        Some(row) => number_of(row, "n")?,
                    });
                    if let Some(row) = rows.first() {
                        for (position, count) in non_empty.iter_mut().enumerate() {
                            *count = number_of(row, &format!("a{position}"))?;
                        }
                    }
                }
                Slot::Distinct(_) | Slot::Extreme(_) => {}
            }
        }
        for (position, index) in counted.iter().enumerate() {
            let (key, aggregate) = aggregates[*index];
            let value = aggregate
                .from_counts(total.unwrap_or(0), non_empty[position])
                .unwrap_or(Value::Null);
            aggregate_values.insert(key.to_string(), value);
        }
        for (index, slot) in slots.iter().enumerate() {
            match slot {
                Slot::Distinct(which) => {
                    let (key, _) = aggregates[*which];
                    let rows = rows_of(&results, index)?;
                    if rows.len() as u64 > DISTINCT_CAP {
                        return unsupported(format!(
                            "`{key}` of `{}`: more than {DISTINCT_CAP} distinct values",
                            object.name_plural
                        ));
                    }
                    let value = if total.unwrap_or(0) == 0 {
                        Value::Null
                    } else {
                        Value::from(rows.len() as u64)
                    };
                    aggregate_values.insert(key.to_string(), value);
                }
                Slot::Extreme(which) => {
                    let (key, _) = aggregates[*which];
                    let value = match rows_of(&results, index)?.first() {
                        Some(row) => match row.get("v").and_then(Value::as_str) {
                            Some(text) => Value::String(datetime_to_shown(text)),
                            None => Value::Null,
                        },
                        None => Value::Null,
                    };
                    aggregate_values.insert(key.to_string(), value);
                }
                Slot::Rows | Slot::Count => {}
            }
        }
        let total_count = if plan.wants_total_count() {
            total
        } else {
            None
        };

        let mut related = Related::new();
        if let Some(node) = plan.node_plan() {
            let refs: Vec<&Data> = stored_rows.iter().collect();
            self.load_related(&relation_ids(node, &refs), &mut related)
                .await?;
        }

        let mut rows = Vec::with_capacity(stored_rows.len());
        for stored in stored_rows {
            let cursor = cursor_of(&terms, &stored)?;
            rows.push(PageRow { stored, cursor });
        }
        let page = PageData {
            rows,
            total_count,
            aggregates: aggregate_values,
            has_next_page,
            has_previous_page: false,
        };
        Ok(Root::Value(shape_connection(
            self.workspace,
            &plan,
            &page,
            &related,
        )?))
    }

    async fn find_one(
        &self,
        object: &ObjectMetadata,
        field: &Field<'static, String>,
        arguments: &Arguments,
    ) -> Result<Root, ExecError> {
        for name in arguments.0.keys() {
            if name != "filter" {
                return unsupported(format!(
                    "the argument `{name}` of `{}`",
                    object.name_singular
                ));
            }
        }
        let filter_value = match arguments.get("filter") {
            Some(Value::Object(map)) if !map.is_empty() => Value::Object(map.clone()),
            _ => {
                return unsupported(format!(
                    "`{}` without a filter (the reference answers with an error)",
                    object.name_singular
                ))
            }
        };
        let plan = plan_node(self.workspace, object, &field.selection_set, 0)?;
        self.guard_node(&plan)?;
        self.guard_arguments(object, &filter_value)?;
        let mut binds = Binds::new();
        let (filtered, rejection) = compile_filter(object, Some(&filter_value), &mut binds)?;
        if let Some(rejection) = rejection {
            return Ok(Root::Rejected(rejection));
        }
        let (source, source_bindings) = object_source(object.id);
        let mut bindings: Bindings = binds.into_map();
        bindings.extend(source_bindings);
        // Two rows are enough to know the filter is not a single record's.
        let statement = format!(
            "SELECT data FROM {source} WHERE {} ORDER BY data.id ASC LIMIT 2;",
            filtered.condition
        );
        let results = self.store.read(&statement, bindings).await?;
        let rows = rows_of(&results, 0)?;
        match rows.len() {
            0 => Ok(Root::NotFound),
            1 => {
                let stored = data_of(&rows[0])?;
                let mut related = Related::new();
                self.load_related(&relation_ids(&plan, &[&stored]), &mut related)
                    .await?;
                Ok(Root::Value(shape_node(
                    self.workspace,
                    &plan,
                    &stored,
                    &related,
                )?))
            }
            _ => unsupported(format!(
                "the filter of `{}` matches several records (which one the reference answers is not stated)",
                object.name_singular
            )),
        }
    }

    /// Refuses a key whose values the store does not hold truly.
    fn guard_key(&self, object: &ObjectMetadata, key: &str) -> Result<(), ExecError> {
        let withheld = self
            .options
            .withheld
            .get(&object.id)
            .is_some_and(|keys| keys.contains(key));
        if withheld {
            return unsupported(format!(
                "`{key}` of `{}`: the key that imported it was shown the reference's placeholder \
                 (FIELD_RESTRICTED_ADDITIONAL_PERMISSIONS_REQUIRED) for some records, so the store \
                 does not hold this field's true values",
                object.name_singular
            ));
        }
        Ok(())
    }

    /// Every name used as a key in a filter or an ordering (field names, parts,
    /// operators - an operator is never a withheld key, and a key that is
    /// only an operand's name cannot occur: operands are values).
    fn guard_arguments(&self, object: &ObjectMetadata, value: &Value) -> Result<(), ExecError> {
        match value {
            Value::Object(map) => {
                for (key, inner) in map {
                    self.guard_key(object, key)?;
                    self.guard_arguments(object, inner)?;
                }
            }
            Value::Array(items) => {
                for item in items {
                    self.guard_arguments(object, item)?;
                }
            }
            _ => {}
        }
        Ok(())
    }

    /// The keys a record plan reads, and the objects of its relations: a key
    /// the store does not hold truly, or a relation to an object that is not
    /// served (its table holds nothing: the relation would answer `null`) is
    /// refused.
    fn guard_node(&self, plan: &NodePlan) -> Result<(), ExecError> {
        let Some(object) = self.workspace.object_by_id(plan.object_id) else {
            return unsupported("an object that is not in the workspace's definitions");
        };
        for item in &plan.items {
            match item {
                NodeItem::Value { stored_key, .. }
                | NodeItem::Composite { stored_key, .. }
                | NodeItem::Files { stored_key, .. } => self.guard_key(object, stored_key)?,
                NodeItem::Relation {
                    join_key, target, ..
                } => {
                    self.guard_key(object, join_key)?;
                    if !self.options.served.contains(&target.object_id) {
                        let name = self
                            .workspace
                            .object_by_id(target.object_id)
                            .map_or("?", |target| target.name_singular.as_str());
                        return unsupported(format!(
                            "the relation to `{name}` selected in `{}`: records of `{name}` are not served natively",
                            object.name_singular
                        ));
                    }
                    self.guard_node(target)?;
                }
                NodeItem::Typename { .. } => {}
            }
        }
        Ok(())
    }

    /// One read per target object: the records with those ids, deleted ones
    /// too (the reference loads a to-one relation `withDeleted`).
    async fn load_related(
        &self,
        wanted: &[(Uuid, Vec<String>)],
        related: &mut Related,
    ) -> Result<(), ExecError> {
        for (object_id, ids) in wanted {
            if ids.is_empty() {
                continue;
            }
            let (source, mut bindings) = object_source(*object_id);
            bindings.insert("crm_ids".into(), Value::from(ids.clone()));
            bindings.insert("crm_n".into(), Value::from(ids.len() as u64));
            let statement =
                format!("SELECT data FROM {source} WHERE data.id IN $crm_ids LIMIT $crm_n;");
            let results = self.store.read(&statement, bindings).await?;
            for row in rows_of(&results, 0)? {
                let data = data_of(row)?;
                if let Some(Value::String(id)) = data.get("id") {
                    related.insert(*object_id, id.clone(), data.clone());
                }
            }
        }
        Ok(())
    }
}

fn rows_of(results: &[Value], index: usize) -> Result<&Vec<Value>, ExecError> {
    results.get(index).and_then(Value::as_array).ok_or_else(|| {
        ExecError::Store(StoreError::Unavailable(format!(
            "statement {index} did not answer a list"
        )))
    })
}

fn data_of(row: &Value) -> Result<Data, ExecError> {
    row.get("data")
        .and_then(Value::as_object)
        .cloned()
        .ok_or_else(|| {
            ExecError::Store(StoreError::Unavailable(
                "a row without a `data` document".into(),
            ))
        })
}

fn number_of(row: &Value, key: &str) -> Result<u64, ExecError> {
    row.get(key).and_then(Value::as_u64).ok_or_else(|| {
        ExecError::Store(StoreError::Unavailable(format!(
            "`{key}` of a count is not a number"
        )))
    })
}

/// The cursor of a row: the values of the ordering's leaves as stored, and the
/// id (upstream's `encodeCursor`).
fn cursor_of(terms: &[Term], stored: &Data) -> Result<String, ExecError> {
    let id = match stored.get("id") {
        Some(Value::String(id)) => id.clone(),
        _ => {
            return Err(ExecError::Store(StoreError::Unavailable(
                "a row without an id".into(),
            )))
        }
    };
    let leaves: Vec<CursorLeaf> = terms
        .iter()
        .map(|term| {
            let mut value = stored.get(&term.leaf.path[0]);
            for segment in &term.leaf.path[1..] {
                value = value.and_then(|v| v.get(segment));
            }
            CursorLeaf {
                path: term.leaf.path.clone(),
                value: Some(value.cloned().unwrap_or(Value::Null)),
            }
        })
        .collect();
    Ok(encode_cursor(&leaves, &id))
}
