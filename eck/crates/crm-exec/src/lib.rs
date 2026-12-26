//! `crm-exec`: runs a classified record operation against a [`Store`] and
//! returns the JSON answer (WP-036).
//!
//! The pure parts live in `crm-core` (`filter`, `order`, `select`); this
//! crate puts them together: it reads the arguments, compiles the statements,
//! runs them through [`Store::read`], loads the relations of a page level by
//! level (one read per level, one statement per relation, never one per
//! parent: the targets of the to-one relations, the records of the to-many
//! relations, WP-049), and shapes the answer. It never writes, and never
//! forwards: what it cannot answer exactly it refuses by name with
//! [`ExecError::Unsupported`] (ARCHITECTURE D4).
//!
//! Every statement it sends has a `LIMIT`; every value is a binding; the table
//! name is bound by [`crm_store::object_source`]; the only names written into
//! statement text are stored keys checked by `crm_core::leaf`.

#![forbid(unsafe_code)]

mod access;
mod correspondence;
pub mod effects;
mod group_by;
mod phone;
mod search;
mod timeline_read;
mod write;
mod zones;

pub use access::{Gate, Gated};
pub use group_by::GROUP_BY_BYTES_MAX;

pub use correspondence::Correspondence;
pub use phone::ProductionPhones;
pub use search::{SearchDefinitions, SearchObject, SEARCH_SCAN_MAX};
pub use write::{instant_now, instant_of_micros, performs, Caller, WriteSetup, MAX_ATTEMPTS};

use std::collections::{HashMap, HashSet};

use crm_core::aggregate::AggregateOp;
use crm_core::args::{to_json, variables_of};
use crm_core::classify::{Document, RecordOperation, RecordRequest};
use crm_core::cursor::{encode_cursor, CursorLeaf};
use crm_core::document::{datetime_to_shown, Data};
use crm_core::filter::{self, RelatedIds};
use crm_core::metadata::{ObjectMetadata, ResolverMethod, WorkspaceMetadata};
use crm_core::order::{self, OrderOptions, Term, TextOrder};
use crm_core::page::{self, Window};
use crm_core::relation::{children_in_order, Children, NESTED_LIMIT};
use crm_core::select::{
    self, plan_connection, plan_node, relation_ids, shape_connection, shape_node, ConnectionPlan,
    NodeItem, NodePlan, PageData, PageRow, Place, Related, ToManyPlan,
};
use crm_core::{Binds, Rejection, Unsupported};
use crm_perm::Access;
use crm_store::{object_source, table_of, Bindings, Store, StoreError};
use graphql_parser::query::{Definition, Field, OperationDefinition, Selection};
use serde_json::{Map, Value};
use uuid::Uuid;

/// Upstream's `QUERY_MAX_RECORDS`: the page size when none is asked for, and
/// the most a page holds (a larger `first` is answered silently with 200).
pub const QUERY_MAX_RECORDS: u64 = 200;

/// The most distinct values `countUniqueValues` counts: the statement returns
/// one row per distinct value, bounded by this (plus one, to see the excess).
const DISTINCT_CAP: u64 = 50_000;

/// The most records a text ordering sorts: the key read carries a limit of this
/// plus one, and more matching records than that is refused by name, never
/// sorted in part (a text ordering above it needs a stored sort key, which is not
/// built - WP-053).
pub const TEXT_ORDER_SCAN_MAX: u64 = 50_000;

/// What a statement of a find-many read answers, in order.
enum Slot {
    Rows,
    /// The ids and text values of every matching record (a text ordering).
    TextKeys,
    Count,
    /// `countUniqueValues` of the aggregate at that index.
    Distinct(usize),
    /// `min` / `max` of the aggregate at that index.
    Extreme(usize),
}

/// What a statement of [`Executor::load_around`] answers.
enum Load {
    /// The target records of a to-one relation, by id.
    ToOne(Uuid),
    /// The records of the to-many relation at that index.
    Rows(usize),
    /// The counts of the to-many relation at that index, per parent.
    Counts(usize),
}

/// The statements of one read of related records. Each has its own names
/// for the table and the values (`crm_t<n>`, `crm_ids<n>`, `crm_n<n>`), so
/// that several run in one call: the table name and every value are
/// bindings, and the only text written into a statement is a stored key that
/// was checked against the object's layout.
#[derive(Default)]
struct Batch {
    text: String,
    bindings: Bindings,
    count: usize,
}

impl Batch {
    /// `SELECT <columns> FROM <table of object> WHERE data.<key> IN <ids>
    /// <condition> <tail> LIMIT <limit>`.
    #[allow(clippy::too_many_arguments)]
    fn add(
        &mut self,
        object: Uuid,
        key: &str,
        ids: Vec<String>,
        limit: u64,
        columns: &str,
        condition: &str,
        tail: &str,
    ) {
        let n = self.count;
        self.count += 1;
        self.bindings
            .insert(format!("crm_t{n}"), Value::from(table_of(object)));
        self.bindings
            .insert(format!("crm_ids{n}"), Value::from(ids));
        self.bindings
            .insert(format!("crm_n{n}"), Value::from(limit));
        self.text.push_str(&format!(
            "SELECT {columns} FROM type::table($crm_t{n}) WHERE data.{key} IN $crm_ids{n}{condition}{tail} LIMIT $crm_n{n};\n"
        ));
    }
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
    /// some records: the import mark's `withheld`). An answer shows the
    /// placeholder, as the reference does to whoever may not read the value; a
    /// request that filters, orders, groups or aggregates by one is refused by name.
    pub withheld: HashMap<Uuid, HashSet<String>>,
    /// The objects whose records depend on who asks (the import mark's
    /// `viewer_scoped`, WP-052): the store holds the rows one viewer saw, and
    /// in development mode the caller of a request is not known, so every
    /// answer about such an object would be a guess. A read or write whose
    /// root, relation, ordering or filter reaches one is refused by name,
    /// before the object's being served is even asked.
    pub viewer_scoped: HashSet<Uuid>,
    /// How many matching records a text ordering sorts at most
    /// ([`TEXT_ORDER_SCAN_MAX`]; a test may set it lower).
    pub text_scan_max: u64,
    /// How many records one search reads at most ([`SEARCH_SCAN_MAX`]; a test may set it lower).
    pub search_scan_max: u64,
    /// How many bytes of the projected values a group-by holds at most ([`GROUP_BY_BYTES_MAX`]; a test may set it lower). Checked
    /// as the rows are taken: a request over it is refused by name before the rest is held.
    pub group_by_bytes_max: usize,
}

impl Options {
    /// The refusal text when `object` is viewer-scoped.
    pub fn viewer_scope_refusal(&self, object: &ObjectMetadata) -> Option<String> {
        self.viewer_scoped.contains(&object.id).then(|| {
            format!(
                "records of `{}` depend on who asks; sessions are not built yet",
                object.name_singular
            )
        })
    }
}

#[derive(Debug, thiserror::Error)]
pub enum ExecError {
    /// Not served: the message names what (the operator, the argument, the
    /// selected field). The gateway answers it with `eck_unsupported`.
    #[error("{0}")]
    Unsupported(String),
    /// The store failed; the request may be retried.
    #[error("the store failed: {0}")]
    Store(#[source] StoreError),
    /// Nothing was written: the request was made from a model the store no longer holds. Whoever took that model makes it again.
    #[error("{}", StoreError::ModelMoved)]
    ModelMoved,
    /// The records are written, and what the request selects of them could not be read. Never to be made again.
    #[error("the records are written, their answer could not be read: {cause}")]
    AnswerUnread {
        cause: String,
        soft_deleted: Vec<Uuid>,
    },
}

impl From<StoreError> for ExecError {
    fn from(error: StoreError) -> Self {
        match error {
            StoreError::ModelMoved => ExecError::ModelMoved,
            other => ExecError::Store(other),
        }
    }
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
    or_rejection(filter::compile(object, filter_value, binds))
}

fn or_rejection(
    compiled: Result<filter::Compiled, Unsupported>,
) -> Result<(filter::Compiled, Option<Rejection>), ExecError> {
    match compiled {
        Ok(compiled) => Ok((compiled, None)),
        Err(Unsupported(_, Some(rejection))) => Ok((
            filter::Compiled {
                condition: "false".into(),
                names_deleted_at: true,
                fields: Vec::new(),
                related: Vec::new(),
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
    /// What each root field asked of the permission rule, as built from its compiled form (empty when permissions are off): the
    /// store-call test checks that no table was touched outside it.
    pub accesses: Vec<Access>,
    /// Whether the request changed the store.
    pub committed: bool,
    /// The records it deleted softly, by its own words: not what went with them.
    pub soft_deleted: Vec<Uuid>,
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
    /// The reference refuses the request with this error entry, known exactly (a group-by's refusals, derived from the
    /// recordings into `compat/group-by-rules.json`): `null` and that entry.
    Answer(Value),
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
    /// The caller's permissions (WP-067). `None` only where no caller is known (development tools and tests): every request of a
    /// gateway with native identity runs under one.
    pub gate: Option<&'a Gate<'a>>,
}

/// A root field compiled, with its access when permissions are on.
enum Prepared<'w> {
    Many(Box<FindManyPlan<'w>>),
    One(Box<FindOnePlan<'w>>),
    Group(Box<group_by::GroupPlan<'w>>),
}

impl Prepared<'_> {
    fn access(&self) -> Option<&Access> {
        match self {
            Prepared::Many(p) => p.access.as_ref(),
            Prepared::One(p) => p.access.as_ref(),
            Prepared::Group(p) => p.access.as_ref(),
        }
    }
    fn cursor_rejection(&self) -> Option<&Rejection> {
        match self {
            Prepared::Many(p) => p.cursor_rejection.as_ref(),
            _ => None,
        }
    }
    /// True when the reference answers the request with an error of its own before permission is looked at (validation).
    fn rejected(&self) -> bool {
        match self {
            Prepared::Many(p) => p.rejection.is_some(),
            Prepared::One(p) => p.rejection.is_some(),
            Prepared::Group(p) => {
                p.rejection.is_some() || matches!(p.planned, crm_core::group_by::Planned::Answer(_))
            }
        }
    }
}

struct FindManyPlan<'w> {
    object: &'w ObjectMetadata,
    plan: ConnectionPlan,
    binds: Binds,
    filtered: filter::Compiled,
    rejection: Option<Rejection>,
    terms: Vec<Term>,
    text_terms: Option<usize>,
    window: Window,
    after: Option<After>,
    /// The reference's error for the cursor: it comes when the statement is built, after the caller's right to the fields was
    /// asked, where the other rejections come before.
    cursor_rejection: Option<Rejection>,
    access: Option<Access>,
}

/// Where a cursor cuts the scan.
struct After {
    /// The condition on the terms the database orders (all of them, or those after the text terms).
    condition: String,
    tables: Vec<(String, Uuid)>,
    /// The cursor's text values, for the terms sorted here.
    text: Vec<Option<String>>,
}

struct FindOnePlan<'w> {
    object: &'w ObjectMetadata,
    plan: NodePlan,
    binds: Binds,
    filtered: filter::Compiled,
    rejection: Option<Rejection>,
    access: Option<Access>,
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
    ///
    /// The order: every root field is compiled first (no store call), then - with permissions on - every access is decided, and only
    /// then does the first store call happen. A refused, empty-matching or unsupported request makes none.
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
        let mut prepared = Vec::new();
        for record_operation in &request.operations {
            let Some(Selection::Field(field)) =
                selection_set.items.get(record_operation.root_index)
            else {
                return unsupported("a root field that is not a field");
            };
            prepared.push((
                record_operation,
                self.prepare_root(record_operation, field, &variables)?,
            ));
        }
        if prepared.len() > 1
            && prepared
                .iter()
                .any(|(_, p)| matches!(p, Prepared::Group(_)))
            && prepared.iter().any(|(_, p)| p.rejected())
        {
            return unsupported(
                "several root fields in one request, a group-by among them and one of them answered by a validation error: the composed answer of such a document was never recorded (a list beside a list is: its rejected root is null, the other is answered)",
            );
        }
        // the gate: validation answers first (a rejected request is not looked at), then permission, before any store call
        let mut gated = Vec::new();
        let mut accesses = Vec::new();
        for (_, p) in &prepared {
            match (p.rejected(), p.access()) {
                (true, _) | (false, None) => gated.push(Gated::Open),
                (false, Some(access)) => {
                    gated.push(self.decide(access)?);
                    accesses.push(access.clone());
                }
            }
        }
        if prepared.len() > 1 && gated.iter().any(|g| !matches!(g, Gated::Open)) {
            return unsupported(
                "several root fields in one request, one of them refused or matching nothing: what the reference answers was never recorded",
            );
        }
        if prepared
            .iter()
            .zip(&gated)
            .any(|((_, p), gate)| p.cursor_rejection().is_some() && !matches!(gate, Gated::Open))
        {
            return unsupported(
                "a cursor the reference rejects in a read the caller has no right to: which it answers first was never recorded",
            );
        }
        let mut data = Map::new();
        let mut errors = Vec::new();
        for ((record_operation, prepared), gate) in prepared.into_iter().zip(gated) {
            let root = match gate {
                Gated::Open => self.run_root(prepared).await?,
                Gated::Refused(entry) => {
                    errors.push(entry);
                    data.insert(record_operation.response_key.clone(), Value::Null);
                    continue;
                }
                Gated::RefusedTarget(_) => {
                    return unsupported("a read that points at a record, as only a write does")
                }
                Gated::MatchNothing => self.match_nothing(prepared)?,
            };
            let value = match root {
                Root::Value(value) => value,
                Root::NotFound => {
                    errors.push(record_not_found());
                    Value::Null
                }
                Root::Rejected(rejection) => {
                    errors.push(rejection.to_json());
                    Value::Null
                }
                Root::Answer(entry) => {
                    errors.push(entry);
                    Value::Null
                }
            };
            data.insert(record_operation.response_key.clone(), value);
        }
        Ok(Executed {
            data: Value::Object(data),
            errors,
            accesses,
            committed: false,
            soft_deleted: Vec::new(),
        })
    }

    /// Compiles one root field: the checks that refuse by name, the plan, the filter and ordering. No store call.
    fn prepare_root<'w>(
        &'w self,
        operation: &RecordOperation,
        field: &Field<'static, String>,
        variables: &Map<String, Value>,
    ) -> Result<Prepared<'w>, ExecError> {
        let Some(object) = self.workspace.object_by_id(operation.object_id) else {
            return unsupported("an object that is not in the workspace's definitions");
        };
        if let Some(why) = self.options.viewer_scope_refusal(object) {
            return unsupported(why);
        }
        // a group-by of an object whose records are not served here is looked at under a gate: an object denied to every caller is
        // answered the reference's permission refusal (nothing is read); anything else is refused by name as before
        let served = self.options.served.contains(&object.id);
        if !served && !(operation.method == ResolverMethod::GroupBy && self.gate.is_some()) {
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
            ResolverMethod::FindMany => self.prepare_find_many(object, field, &arguments),
            ResolverMethod::FindOne => self.prepare_find_one(object, field, &arguments),
            ResolverMethod::GroupBy => Ok(Prepared::Group(Box::new(
                self.prepare_group_by(object, field, &arguments, served)?,
            ))),
            other => unsupported(format!(
                "the {other:?} operation on `{}`",
                object.name_singular
            )),
        }
    }

    async fn run_root(&self, prepared: Prepared<'_>) -> Result<Root, ExecError> {
        match prepared {
            Prepared::Many(plan) => {
                if let Some(rejection) = plan.rejection.clone().or(plan.cursor_rejection.clone()) {
                    return Ok(Root::Rejected(rejection));
                }
                self.run_find_many(*plan).await
            }
            Prepared::One(plan) => {
                if let Some(rejection) = plan.rejection.clone() {
                    return Ok(Root::Rejected(rejection));
                }
                self.run_find_one(*plan).await
            }
            Prepared::Group(plan) => self.run_group_by(*plan).await,
        }
    }

    /// The answer of a read whose filter reaches a forbidden object only through a relation: no rows, a total of 0, no store call.
    fn match_nothing(&self, prepared: Prepared<'_>) -> Result<Root, ExecError> {
        match prepared {
            Prepared::One(_) => Ok(Root::NotFound),
            Prepared::Group(_) => unsupported(
                "group-by (permission): a filter that matches nothing in a group-by: never recorded",
            ),
            Prepared::Many(plan) => {
                if !plan.plan.aggregates().is_empty() {
                    return unsupported(
                        "a filter that matches nothing in a read that also asks for aggregates: never recorded",
                    );
                }
                let (has_next_page, has_previous_page) = plan.window.flags(false);
                let page = PageData {
                    rows: Vec::new(),
                    total_count: plan.plan.wants_total_count().then_some(0),
                    aggregates: HashMap::new(),
                    has_next_page,
                    has_previous_page,
                };
                shaped(shape_connection(
                    self.workspace,
                    &plan.plan,
                    &page,
                    &Related::new(),
                ))
            }
        }
    }

    /// Everything a find-many needs that does not touch the store: the arguments, the plan of the selection, the compiled filter and
    /// ordering, the access it makes (when permissions are on). The one compiled form: what it reads is what is asked of the gate.
    fn prepare_find_many<'w>(
        &'w self,
        object: &'w ObjectMetadata,
        field: &Field<'static, String>,
        arguments: &Arguments,
    ) -> Result<Prepared<'w>, ExecError> {
        for name in arguments.0.keys() {
            if !matches!(
                name.as_str(),
                "first" | "last" | "offset" | "before" | "after" | "filter" | "orderBy"
            ) {
                return unsupported(format!("the argument `{name}` of `{}`", object.name_plural));
            }
        }
        let (window, window_rejection) = match page::window(&arguments.0) {
            Ok(window) => (window, None),
            Err(Unsupported(_, Some(rejection))) => (page::window(&Map::new())?, Some(rejection)),
            Err(other) => return Err(other.into()),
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
        let (filtered, rejection) =
            self.compile_record_filter(object, arguments.get("filter"), &mut binds)?;
        // the arguments are looked at before the filter is
        let rejection = window_rejection.or(rejection);
        let terms = order::compile_in(
            self.workspace,
            object,
            arguments.get("orderBy"),
            &OrderOptions {
                text: self.options.text_order,
            },
        )?;
        for term in &terms {
            if let Some(via) = &term.via {
                // an ordering by a related record reads its table: it must be
                // served, and neither it nor the join column may be withheld
                self.guard_key(object, &via.join_key)?;
                let Some(target) = self.workspace.object_by_id(via.target) else {
                    return unsupported("an object that is not in the workspace's definitions");
                };
                if let Some(why) = self.options.viewer_scope_refusal(target) {
                    return unsupported(format!("`orderBy` on `{}`: {why}", term.leaf.display));
                }
                if !self.options.served.contains(&target.id) {
                    return unsupported(format!(
                        "`orderBy` on `{}`: records of `{}` are not served natively",
                        term.leaf.display, target.name_singular
                    ));
                }
                if let Some(first) = term.leaf.path.first() {
                    self.guard_key(target, first)?;
                }
            }
        }
        let text_terms = if self.options.text_order == TextOrder::Collate {
            order::text_plan(&terms)?
        } else {
            None
        };
        let mut after = None;
        let mut cursor_rejection = None;
        if let Some(cursor) = &window.cursor {
            match page::cursor_values(cursor, &terms) {
                Ok(None) => {}
                Ok(Some(values)) => {
                    let scan = page::scan_terms(&terms, window.backward);
                    let texts = text_terms.unwrap_or(0);
                    let mut tables = Vec::new();
                    let condition = page::keyset_sql(
                        &scan[texts..],
                        texts,
                        &values[texts..],
                        &mut binds,
                        &mut tables,
                    );
                    after = Some(After {
                        condition,
                        tables,
                        text: values[..texts]
                            .iter()
                            .map(|value| value.as_str().map(str::to_owned))
                            .collect(),
                    });
                }
                Err(Unsupported(_, Some(rejection))) => cursor_rejection = Some(rejection),
                Err(other) => return Err(other.into()),
            }
        }
        let access = match self.gate {
            None => None,
            Some(_) => Some(self.read_access(
                object,
                &plan,
                arguments.get("filter"),
                &filtered.fields,
                &terms,
            )?),
        };
        Ok(Prepared::Many(Box::new(FindManyPlan {
            object,
            plan,
            binds,
            filtered,
            rejection,
            terms,
            text_terms,
            window,
            after,
            cursor_rejection,
            access,
        })))
    }

    async fn run_find_many(&self, prepared: FindManyPlan<'_>) -> Result<Root, ExecError> {
        let FindManyPlan {
            object,
            plan,
            binds,
            filtered,
            rejection: _,
            terms,
            text_terms,
            window,
            after,
            cursor_rejection: _,
            access: _,
        } = prepared;
        let scan = page::scan_terms(&terms, window.backward);
        let text_keys = text_terms.map(|n| order::text_keys_sql(&scan, n));
        let ordering = order::to_sql(&scan);
        let (source, source_bindings) = object_source(object.id);
        let mut bindings: Bindings = binds.into_map();
        bindings.extend(source_bindings);
        self.read_related_ids(&filtered.related, &mut bindings)
            .await?;
        let ordering_bindings = match &text_keys {
            Some(keys) => &keys.bindings,
            None => &ordering.bindings,
        };
        let cursor_tables = after.iter().flat_map(|after| &after.tables);
        for (name, object_id) in ordering_bindings.iter().chain(cursor_tables) {
            bindings.insert(name.clone(), Value::from(table_of(*object_id)));
        }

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
        let text_read = text_keys.as_ref().filter(|_| plan.wants_rows());
        if let Some(keys) = text_read {
            bindings.insert(
                "crm_scan".into(),
                Value::from(self.options.text_scan_max + 1),
            );
            let past = after.as_ref().map_or(String::new(), |after| {
                format!(", {} AS crm_after", after.condition)
            });
            statements.push_str(&format!(
                "SELECT data.id AS crm_id{}{past} FROM {source} WHERE {} ORDER BY {} LIMIT $crm_scan;\n",
                keys.columns, filtered.condition, keys.order_by
            ));
            slots.push(Slot::TextKeys);
        } else if plan.wants_rows() {
            bindings.insert("crm_limit".into(), Value::from(window.size + 1));
            bindings.insert("crm_offset".into(), Value::from(window.offset));
            let past = after
                .as_ref()
                .map_or(String::new(), |after| format!(" AND {}", after.condition));
            statements.push_str(&format!(
                "SELECT data{} FROM {source} WHERE {}{past} ORDER BY {} LIMIT $crm_limit START $crm_offset;\n",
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
        let (_, source_only) = object_source(object.id);
        let results = if statements.is_empty() {
            Vec::new()
        } else {
            self.store.read(&statements, bindings).await?
        };

        let mut stored_rows: Vec<Data> = Vec::new();
        // the values of the terms through a relation, per row: the record does not hold them, its cursor does
        let mut through: Vec<Vec<Value>> = Vec::new();
        let mut more = false;
        let mut total: Option<u64> = None;
        let mut non_empty: Vec<u64> = vec![0; counted.len()];
        let mut aggregate_values: HashMap<String, Value> = HashMap::new();
        for (index, slot) in slots.iter().enumerate() {
            match slot {
                Slot::Rows => {
                    let rows = rows_of(&results, index)?;
                    more = rows.len() as u64 > window.size;
                    for row in rows.iter().take(window.size as usize) {
                        stored_rows.push(data_of(row)?);
                        through.push(related_values(&terms, 0, row));
                    }
                }
                Slot::TextKeys => {
                    let text_terms = text_terms.expect("a text ordering");
                    let rows = rows_of(&results, index)?;
                    let cursor = after.as_ref().map(|after| after.text.as_slice());
                    let sorted = self.sort_text_keys(object, &scan[..text_terms], rows, cursor)?;
                    let from = (window.offset as usize).min(sorted.len());
                    let to = from.saturating_add(window.size as usize).min(sorted.len());
                    more = sorted.len() > to;
                    let page = &sorted[from..to];
                    stored_rows = self.read_page(object, &source_only, page).await?;
                    if terms.iter().any(|term| term.via.is_some()) {
                        let by_id: HashMap<&str, &Value> = rows
                            .iter()
                            .filter_map(|row| Some((row.get("crm_id")?.as_str()?, row)))
                            .collect();
                        for id in page {
                            let row = by_id.get(id.as_str()).copied().unwrap_or(&Value::Null);
                            through.push(related_values(&terms, text_terms, row));
                        }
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
                Slot::Rows | Slot::TextKeys | Slot::Count => {}
            }
        }
        let total_count = if plan.wants_total_count() {
            total
        } else {
            None
        };

        let mut related = Related::new();
        if let Some(node) = plan.node_plan() {
            self.show_timeline(node, &mut stored_rows).await?;
            let refs: Vec<&Data> = stored_rows.iter().collect();
            self.load_around(node, &refs, &mut related).await?;
        }

        let mut rows = Vec::with_capacity(stored_rows.len());
        let mut through = through.into_iter();
        for stored in stored_rows {
            let cursor = cursor_of(&terms, &stored, through.next().as_deref())?;
            rows.push(PageRow { stored, cursor });
        }
        if window.backward {
            rows.reverse();
        }
        let (has_next_page, has_previous_page) = window.flags(more);
        let page = PageData {
            rows,
            total_count,
            aggregates: aggregate_values,
            has_next_page,
            has_previous_page,
        };
        shaped(shape_connection(self.workspace, &plan, &page, &related))
    }

    fn prepare_find_one<'w>(
        &'w self,
        object: &'w ObjectMetadata,
        field: &Field<'static, String>,
        arguments: &Arguments,
    ) -> Result<Prepared<'w>, ExecError> {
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
        let plan = plan_node(self.workspace, object, &field.selection_set, &Place::root())?;
        self.guard_node(&plan)?;
        self.guard_arguments(object, &filter_value)?;
        let mut binds = Binds::new();
        let (filtered, rejection) =
            self.compile_record_filter(object, Some(&filter_value), &mut binds)?;
        let access = match self.gate {
            None => None,
            Some(_) => {
                Some(self.read_access_one(object, &plan, Some(&filter_value), &filtered.fields)?)
            }
        };
        Ok(Prepared::One(Box::new(FindOnePlan {
            object,
            plan,
            binds,
            filtered,
            rejection,
            access,
        })))
    }

    async fn run_find_one(&self, prepared: FindOnePlan<'_>) -> Result<Root, ExecError> {
        let FindOnePlan {
            object,
            plan,
            binds,
            filtered,
            rejection: _,
            access: _,
        } = prepared;
        let (source, source_bindings) = object_source(object.id);
        let mut bindings: Bindings = binds.into_map();
        bindings.extend(source_bindings);
        self.read_related_ids(&filtered.related, &mut bindings)
            .await?;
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
                let mut stored = [data_of(&rows[0])?];
                self.show_timeline(&plan, &mut stored).await?;
                let mut related = Related::new();
                self.load_around(&plan, &[&stored[0]], &mut related).await?;
                shaped(shape_node(self.workspace, &plan, &stored[0], &related))
            }
            _ => unsupported(format!(
                "the filter of `{}` matches several records (which one the reference answers is not stated)",
                object.name_singular
            )),
        }
    }

    /// The filter of a read that may go through a one-to-many relation, with what such a filter asks of both objects looked at.
    fn compile_record_filter(
        &self,
        object: &ObjectMetadata,
        filter_value: Option<&Value>,
        binds: &mut Binds,
    ) -> Result<(filter::Compiled, Option<Rejection>), ExecError> {
        let compiled = filter::compile_in(self.workspace, object, filter_value, binds);
        let (compiled, rejection) = or_rejection(compiled)?;
        for related in &compiled.related {
            let Some(target) = self.workspace.object_by_id(related.object) else {
                return unsupported("an object that is not in the workspace's definitions");
            };
            if !self.options.served.contains(&target.id) {
                return unsupported(format!(
                    "a filter of `{}` through a relation: records of `{}` are not served natively",
                    object.name_plural, target.name_singular
                ));
            }
            self.guard_key(target, &related.join_key)?;
            for side in [object, target] {
                if self.reads_in_part(side.id) {
                    return unsupported(format!(
                        "a filter of `{}` through a relation: the caller may read some records of `{}` only",
                        object.name_plural, side.name_singular
                    ));
                }
            }
        }
        Ok((compiled, rejection))
    }

    /// Reads the parents each relation of a filter names and binds them where its condition expects them.
    async fn read_related_ids(
        &self,
        related: &[RelatedIds],
        bindings: &mut Bindings,
    ) -> Result<(), ExecError> {
        if related.is_empty() {
            return Ok(());
        }
        let mut asked = bindings.clone();
        asked.insert("crm_distinct_cap".into(), Value::from(DISTINCT_CAP + 1));
        let mut statements = String::new();
        for (index, related) in related.iter().enumerate() {
            let key = &related.join_key;
            asked.insert(
                format!("crm_related{index}"),
                Value::from(table_of(related.object)),
            );
            statements.push_str(&format!(
                "SELECT data.{key} AS v FROM type::table($crm_related{index}) WHERE {} AND data.{key} != NONE AND data.{key} != NULL GROUP BY v LIMIT $crm_distinct_cap;\n",
                related.condition
            ));
        }
        let results = self.store.read(&statements, asked).await?;
        for (index, related) in related.iter().enumerate() {
            let rows = rows_of(&results, index)?;
            if rows.len() as u64 > DISTINCT_CAP {
                return unsupported(format!(
                    "a filter through a relation that more than {DISTINCT_CAP} records meet"
                ));
            }
            let ids = rows.iter().filter_map(|row| row.get("v").cloned());
            bindings.insert(related.binding.clone(), ids.collect());
        }
        Ok(())
    }

    /// The ids of a text ordering's key read, sorted by the text terms (`terms`), those after the cursor when there is one:
    /// refuses by name when more records matched than the scan holds, or when a value is not text.
    fn sort_text_keys(
        &self,
        object: &ObjectMetadata,
        terms: &[Term],
        rows: &[Value],
        cursor: Option<&[Option<String>]>,
    ) -> Result<Vec<String>, ExecError> {
        if rows.len() as u64 > self.options.text_scan_max {
            return unsupported(format!(
                "ordering more than {} records of `{}` by text needs a stored sort key, which is not built",
                self.options.text_scan_max, object.name_plural
            ));
        }
        let mut keyed = Vec::with_capacity(rows.len());
        for row in rows {
            let Some(id) = row.get("crm_id").and_then(Value::as_str) else {
                return Err(ExecError::Store(StoreError::Unavailable(
                    "a key row without an id".into(),
                )));
            };
            let mut values = Vec::with_capacity(terms.len());
            for (index, term) in terms.iter().enumerate() {
                values.push(match row.get(format!("crm_t{index}")) {
                    None | Some(Value::Null) => None,
                    Some(Value::String(text)) => Some(text.clone()),
                    Some(_) => {
                        return unsupported(format!(
                            "`orderBy` on `{}`: a stored value that is not text",
                            term.leaf.display
                        ))
                    }
                });
            }
            keyed.push(order::KeyRow {
                id: id.to_owned(),
                values,
            });
        }
        let directions: Vec<order::Direction> = terms.iter().map(|term| term.direction).collect();
        let mut sorted = order::sort_by_text(&directions, keyed)?;
        if let Some(cursor) = cursor {
            let rest_after: HashSet<String> = rows
                .iter()
                .filter(|row| row.get("crm_after") == Some(&Value::Bool(true)))
                .filter_map(|row| Some(row.get("crm_id")?.as_str()?.to_owned()))
                .collect();
            sorted = order::after_text_cursor(&directions, sorted, cursor, &rest_after)?;
        }
        Ok(sorted.into_iter().map(|row| row.id).collect())
    }

    /// The documents of a page of ids, in the order of the ids (one statement, by record id: about seven times faster
    /// than a `WHERE data.id IN` scan of a table of 21,000 records, measured on the embedded engine).
    async fn read_page(
        &self,
        object: &ObjectMetadata,
        source_bindings: &Bindings,
        ids: &[String],
    ) -> Result<Vec<Data>, ExecError> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        let mut bindings: Bindings = source_bindings.clone();
        bindings.insert("crm_pids".into(), Value::from(ids.to_vec()));
        let results = self
            .store
            .read(
                "SELECT data FROM array::map($crm_pids, |$i| type::record($crm_table, $i));",
                bindings,
            )
            .await?;
        let mut by_id: HashMap<String, Data> = HashMap::new();
        for row in rows_of(&results, 0)? {
            let data = data_of(row)?;
            if let Some(Value::String(id)) = data.get("id") {
                by_id.insert(id.clone(), data.clone());
            }
        }
        let mut page = Vec::with_capacity(ids.len());
        for id in ids {
            let Some(data) = by_id.remove(id) else {
                return Err(ExecError::Store(StoreError::Unavailable(format!(
                    "a record of `{}` changed between the key read and the page read; ask again",
                    object.name_singular
                ))));
            };
            page.push(data);
        }
        Ok(page)
    }

    /// Refuses a key whose values the store does not hold truly.
    fn guard_key(&self, object: &ObjectMetadata, key: &str) -> Result<(), ExecError> {
        let withheld = self
            .options
            .withheld
            .get(&object.id)
            .is_some_and(|keys| keys.contains(key));
        if withheld {
            return Err(select::withheld(object, key).into());
        }
        Ok(())
    }

    /// The object a key of a filter or an ordering leads to, when it names a relation.
    fn reached(&self, object: &ObjectMetadata, key: &str) -> Option<&ObjectMetadata> {
        object
            .field_by_name(key)
            .filter(|field| field.field_type.is_relation())
            .and_then(|field| field.relation.as_ref())
            .and_then(|relation| relation.target_object_id)
            .and_then(|id| self.workspace.object_by_id(id))
    }

    /// Whether the caller may read some records of the object and not others: a rule over its rows decides which.
    fn reads_in_part(&self, object: Uuid) -> bool {
        let id = object.to_string();
        self.gate.is_some_and(|gate| {
            let rights = gate.computed.objects.iter().find(|o| o.object_id == id);
            rights.is_some_and(|rights| !rights.can_read && rights.can_read_some)
        })
    }

    /// A key of a filter or an ordering that names a relation to an object whose records depend on who asks
    /// reaches that object's records: refused by name (WP-052).
    fn guard_viewer_scope(&self, object: &ObjectMetadata, key: &str) -> Result<(), ExecError> {
        let target = self.reached(object, key);
        if let Some(why) = target.and_then(|target| self.options.viewer_scope_refusal(target)) {
            return unsupported(format!(
                "`{key}` of `{}` in a filter or an ordering: {why}",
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
                    self.guard_viewer_scope(object, key)?;
                    if key == "properties"
                        && self.is_timeline(object.id).is_some()
                        && self.is_restricted()
                    {
                        return unsupported(
                            "`properties` of a timeline activity in a filter or an ordering, by a caller who may not read everything: they hold values of other records",
                        );
                    }
                    // what stands below a relation are keys of the object it leads to
                    self.guard_arguments(self.reached(object, key).unwrap_or(object), inner)?;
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

    /// The relations of a record plan: one through a join column the store
    /// does not hold truly, or to an object that is not served (its table holds
    /// nothing: the relation would answer `null`) is refused.
    fn guard_node(&self, plan: &NodePlan) -> Result<(), ExecError> {
        let Some(object) = self.workspace.object_by_id(plan.object_id) else {
            return unsupported("an object that is not in the workspace's definitions");
        };
        for item in &plan.items {
            match item {
                NodeItem::Relation {
                    join_key, target, ..
                } => {
                    self.guard_key(object, join_key)?;
                    if let Some(why) = self
                        .workspace
                        .object_by_id(target.object_id)
                        .and_then(|target| self.options.viewer_scope_refusal(target))
                    {
                        return unsupported(format!(
                            "the relation selected in `{}`: {why}",
                            object.name_singular
                        ));
                    }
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
                NodeItem::ToMany(many) => {
                    let Some(target) = self.workspace.object_by_id(many.target) else {
                        return unsupported("an object that is not in the workspace's definitions");
                    };
                    if let Some(why) = self.options.viewer_scope_refusal(target) {
                        return unsupported(format!(
                            "the relation `{}` selected in `{}`: {why}",
                            many.field, object.name_singular
                        ));
                    }
                    if !self.options.served.contains(&target.id) {
                        return unsupported(format!(
                            "the relation `{}` selected in `{}`: records of `{}` are not served natively",
                            many.field, object.name_singular, target.name_singular
                        ));
                    }
                    self.guard_key(target, &many.join_key)?;
                    if let Some(node) = many.connection.node_plan() {
                        self.guard_node(node)?;
                    }
                }
                NodeItem::Value { .. }
                | NodeItem::Composite { .. }
                | NodeItem::Files { .. }
                | NodeItem::Typename { .. }
                | NodeItem::Null { .. } => {}
            }
        }
        Ok(())
    }

    /// Loads what the records of a page need beyond themselves, level by
    /// level: for each level one read, with one statement per relation (never
    /// one per parent), holding the targets of the to-one relations and the
    /// records of the to-many relations.
    async fn load_around(
        &self,
        plan: &NodePlan,
        parents: &[&Data],
        related: &mut Related,
    ) -> Result<(), ExecError> {
        let mut queue: Vec<(&NodePlan, Vec<Data>)> =
            vec![(plan, parents.iter().map(|row| (*row).clone()).collect())];
        while let Some((plan, rows)) = queue.pop() {
            let parents: Vec<&Data> = rows.iter().collect();
            self.load_level(plan, &parents, related, &mut queue).await?;
        }
        Ok(())
    }

    /// One level of [`Executor::load_around`]: one read for the relations of
    /// `plan` over `parents`, and the levels below that the answer shows,
    /// pushed on `queue`.
    async fn load_level<'p>(
        &self,
        plan: &'p NodePlan,
        parents: &[&Data],
        related: &mut Related,
        queue: &mut Vec<(&'p NodePlan, Vec<Data>)>,
    ) -> Result<(), ExecError> {
        let to_one = relation_ids(plan, parents);
        let to_many = plan.to_many();
        let mut parent_ids: Vec<String> = Vec::new();
        for parent in parents {
            if let Some(Value::String(id)) = parent.get("id") {
                if !parent_ids.contains(id) {
                    parent_ids.push(id.clone());
                }
            }
        }

        let mut batch = Batch::default();
        let mut loads: Vec<Load> = Vec::new();
        for (object, ids) in &to_one {
            if !ids.is_empty() {
                batch.add(*object, "id", ids.clone(), ids.len() as u64, "data", "", "");
                loads.push(Load::ToOne(*object));
            }
        }
        if !parent_ids.is_empty() {
            for (index, many) in to_many.iter().enumerate() {
                let Some(target) = self.workspace.object_by_id(many.target) else {
                    return unsupported("an object that is not in the workspace's definitions");
                };
                // `join_key` is a key of the target's stored layout, checked
                // to be an identifier when the plan was made.
                let key = many.join_key.as_str();
                let parents_n = parent_ids.len() as u64;
                let live = live_condition(target);
                if many.connection.wants_rows() {
                    // one more than the answer can show: then the records are picked by their keys
                    let limit = parents_n * NESTED_LIMIT + 1;
                    let ids = parent_ids.clone();
                    batch.add(many.target, key, ids, limit, "data", live, "");
                    loads.push(Load::Rows(index));
                } else {
                    let columns = format!("data.{key} AS k, count() AS n");
                    let ids = parent_ids.clone();
                    batch.add(
                        many.target,
                        key,
                        ids,
                        parents_n,
                        &columns,
                        live,
                        " GROUP BY k",
                    );
                    loads.push(Load::Counts(index));
                }
            }
        }
        if loads.is_empty() {
            return Ok(());
        }
        let results = self.store.read(&batch.text, batch.bindings).await?;

        let mut with_rows: Vec<&ToManyPlan> = Vec::new();
        for (slot, load) in loads.iter().enumerate() {
            match load {
                Load::ToOne(object) => {
                    let mut rows = Vec::new();
                    for row in rows_of(&results, slot)? {
                        rows.push(data_of(row)?);
                    }
                    for item in &plan.items {
                        if let NodeItem::Relation { target, .. } = item {
                            if target.object_id == *object {
                                self.show_timeline(target, &mut rows).await?;
                            }
                        }
                    }
                    for data in rows {
                        if let Some(Value::String(id)) = data.get("id") {
                            related.insert(*object, id.clone(), data.clone());
                        }
                    }
                }
                Load::Rows(index) => {
                    let many = to_many[*index];
                    let target = self.workspace.object_by_id(many.target).ok_or_else(|| {
                        ExecError::Unsupported(
                            "an object that is not in the workspace's definitions".into(),
                        )
                    })?;
                    let read = rows_of(&results, slot)?;
                    let children = if read.len() as u64 > parent_ids.len() as u64 * NESTED_LIMIT {
                        self.pick_children(target, many, &parent_ids).await?
                    } else {
                        let mut rows = read.iter().map(data_of).collect::<Result<Vec<_>, _>>()?;
                        if let Some(node) = many.connection.node_plan() {
                            self.show_timeline(node, &mut rows).await?;
                        }
                        Children::from_rows(&many.join_key, many.first, rows)
                    };
                    related.insert_children(&many.path, children);
                    with_rows.push(many);
                }
                Load::Counts(index) => {
                    let many = to_many[*index];
                    let mut counts: Vec<(String, u64)> = Vec::new();
                    for row in rows_of(&results, slot)? {
                        let parent = row.get("k").and_then(Value::as_str).ok_or_else(|| {
                            ExecError::Store(StoreError::Unavailable(
                                "a count of related records without its parent".into(),
                            ))
                        })?;
                        counts.push((parent.to_string(), number_of(row, "n")?));
                    }
                    related.insert_children(
                        &many.path,
                        Children::counted(counts.iter().map(|(p, n)| (p.as_str(), *n))),
                    );
                }
            }
        }

        // The levels below: the nodes of the to-many relations, and the
        // targets of the to-one relations. A level with no relation of its own
        // is not queued.
        for many in &with_rows {
            let (Some(node), Some(children)) =
                (many.connection.node_plan(), related.children(&many.path))
            else {
                continue;
            };
            let rows: Vec<Data> = children.all_rows().into_iter().cloned().collect();
            if rows.is_empty() || !node.has_relations() {
                continue;
            }
            queue.push((node, rows));
        }
        for item in &plan.items {
            let NodeItem::Relation {
                join_key, target, ..
            } = item
            else {
                continue;
            };
            if !target.has_relations() {
                continue;
            }
            let mut rows: Vec<Data> = Vec::new();
            let mut seen: Vec<&str> = Vec::new();
            for parent in parents {
                let Some(Value::String(id)) = parent.get(join_key) else {
                    continue;
                };
                if seen.contains(&id.as_str()) {
                    continue;
                }
                seen.push(id.as_str());
                if let Some(data) = related.get(target.object_id, id) {
                    if !data.get("deletedAt").is_some_and(|value| !value.is_null()) {
                        rows.push(data.clone());
                    }
                }
            }
            if !rows.is_empty() {
                queue.push((target.as_ref(), rows));
            }
        }
        Ok(())
    }
}

impl Executor<'_> {
    /// The children of parents that have more than the answer shows: their keys first, then the documents of those shown.
    async fn pick_children(
        &self,
        target: &ObjectMetadata,
        many: &ToManyPlan,
        parents: &[String],
    ) -> Result<Children, ExecError> {
        let (source, table) = object_source(target.id);
        let mut bindings = table.clone();
        bindings.insert("crm_parents".into(), Value::from(parents.to_vec()));
        bindings.insert(
            "crm_scan".into(),
            Value::from(self.options.text_scan_max + 1),
        );
        let key = many.join_key.as_str();
        let live = live_condition(target);
        let statement = format!(
            "SELECT data.id AS id, data.{key} AS k, data.createdAt AS c FROM {source} WHERE data.{key} IN $crm_parents{live} LIMIT $crm_scan;"
        );
        let results = self.store.read(&statement, bindings).await?;
        let keys = rows_of(&results, 0)?;
        if keys.len() as u64 > self.options.text_scan_max {
            return unsupported(format!(
                "`{}`: more than {} related records",
                many.field, self.options.text_scan_max
            ));
        }
        let text =
            |row: &Value, name: &str| row.get(name).and_then(Value::as_str).map(str::to_owned);
        let mut by_parent: HashMap<String, Vec<(Option<String>, String)>> = HashMap::new();
        for row in keys {
            if let (Some(parent), Some(id)) = (text(row, "k"), text(row, "id")) {
                by_parent
                    .entry(parent)
                    .or_default()
                    .push((text(row, "c"), id));
            }
        }
        let mut groups = Vec::with_capacity(by_parent.len());
        for (parent, children) in by_parent {
            let count = children.len() as u64;
            let shown = children_in_order(children, many.first, Clone::clone);
            groups.push((parent, count, shown));
        }
        let ids: Vec<String> = groups
            .iter()
            .flat_map(|(_, _, shown)| shown.iter().map(|(_, id)| id.clone()))
            .collect();
        let mut documents = self.read_page(target, &table, &ids).await?;
        if let Some(node) = many.connection.node_plan() {
            self.show_timeline(node, &mut documents).await?;
        }
        let mut documents = documents.into_iter();
        Ok(Children::from_groups(groups.into_iter().map(
            |(parent, count, shown)| {
                let rows = documents.by_ref().take(shown.len()).collect();
                (parent, count, rows)
            },
        )))
    }
}

/// What shaping came to: the answer; the reference's own error where shaping
/// found it to be that (a record deeper than the reference allows); or a
/// refusal.
fn shaped(result: Result<Value, Unsupported>) -> Result<Root, ExecError> {
    match result {
        Ok(value) => Ok(Root::Value(value)),
        Err(Unsupported(_, Some(rejection))) => Ok(Root::Rejected(rejection)),
        Err(other) => Err(other.into()),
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

/// What a statement adds to leave soft-deleted records out.
fn live_condition(object: &ObjectMetadata) -> &'static str {
    if object.has_deleted_at() {
        " AND (data.deletedAt = NONE OR data.deletedAt = NULL)"
    } else {
        ""
    }
}

fn number_of(row: &Value, key: &str) -> Result<u64, ExecError> {
    row.get(key).and_then(Value::as_u64).ok_or_else(|| {
        ExecError::Store(StoreError::Unavailable(format!(
            "`{key}` of a count is not a number"
        )))
    })
}

/// The values of the terms through a relation, as the columns of a row hold them (`texts`: how many terms were sorted here).
fn related_values(terms: &[Term], texts: usize, row: &Value) -> Vec<Value> {
    terms
        .iter()
        .enumerate()
        .filter(|(_, term)| term.via.is_some())
        .map(|(index, _)| {
            let column = if index < texts { "t" } else { "v" };
            let value = row.get(format!("crm_{column}{index}"));
            value.cloned().unwrap_or(Value::Null)
        })
        .collect()
}

/// The cursor of a row: the values of the ordering's leaves as stored, and the
/// id (upstream's `encodeCursor`). `through` holds the values of the terms
/// through a relation; without it the cursor leaves them out, as the
/// reference's cursors of a group-by do.
fn cursor_of(
    terms: &[Term],
    stored: &Data,
    through: Option<&[Value]>,
) -> Result<String, ExecError> {
    let id = match stored.get("id") {
        Some(Value::String(id)) => id.clone(),
        _ => {
            return Err(ExecError::Store(StoreError::Unavailable(
                "a row without an id".into(),
            )))
        }
    };
    let shows_related = through.is_some();
    let mut through = through.unwrap_or_default().iter();
    let leaves: Vec<CursorLeaf> = terms
        .iter()
        .filter(|term| shows_related || term.via.is_none())
        .map(|term| {
            if term.via.is_some() {
                return CursorLeaf {
                    path: term.cursor_path(),
                    value: through.next().cloned(),
                };
            }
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
