//! View writes (WP-064 stage 2b-2): a `POST /metadata` whose only root field is one of the seventeen view mutations of the
//! frontend becomes a write of the stored workspace state.
//!
//! The order is the one of the records: **identity** (the caller the gateway authenticated; with native identity or native
//! writes off a view write is refused by name), the **caller's computed permissions** (`crm-perm`: the flags, per object
//! readable or not), `Meta` and `Stored` from the in-memory state, the **rule** (`crm_views::apply`, through `State::write`),
//! then `State::apply_effects` (inside `State::write`), the **store's write** (one transaction, checked against the mark's
//! generation and revision), the **swap** of the in-memory state, and only then the **frames** to the event streams.
//!
//! * Writes of one workspace are serialised in this process (`StateServing::writing`), and the whole write runs in a task of
//!   its own: a client that goes away between the commit and the swap does not leave a committed write unannounced.
//! * "The state moved" (the mark is not the one the rule was applied to, or a `TransactionConflict`): the state is read
//!   again and the rule applied again, a bounded number of times, then refused by name.
//! * A refusal of the rule is answered in its words and an `unsupported` by name; **neither calls the store**. The answer of an
//!   accepted write is projected through the request's selection **before** the store is written, so a selection the answer
//!   cannot satisfy is refused by name and never leaves a committed write behind.
//! * A store write that fails leaves the in-memory state as it was and sends no frame.

use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;

use async_trait::async_trait;
use crm_state::norm::State;
use crm_state::query::{collect_fields, effective_variables, parse, pick_operation, Sel};
use crm_state::schema::{Kind, TypeRef};
use crm_state::viewstate::{StoredControl, StoredViewRow, Written};
use crm_store::{StateChange, StateWriteError};
use crm_views::{Caller, CallerKind, Context, Effects, Mutation, Rules, Source};
use graphql_parser::query as gql;
use serde_json::{json, Map, Value};
use tracing::{info, warn};
use uuid::Uuid;

use super::{StateServing, StateVerdict};
use crate::native::refusal;

/// How often a write whose state moved is made again before it is refused by name.
pub const MAX_ATTEMPTS: usize = 4;

/// Who asks, as a view write needs it, made only for a view write.
#[derive(Debug, Clone)]
pub struct ViewCaller {
    pub kind: CallerKind,
    /// The user workspace of a session (here: the membership's id, which is the workspace member's id); none for a key.
    pub user_workspace_id: Option<String>,
    pub workspace_id: String,
    /// The permission flags the caller holds (`crm-perm`), by name.
    pub flags: BTreeSet<String>,
    /// The ids of the objects whose records the caller may read.
    pub readable_objects: BTreeSet<String>,
}

/// The caller of the request being handled. `Err` is the reason a caller cannot be told (no role, a role the permission rule
/// refuses...): the write is refused by name with it.
#[async_trait]
pub trait Callers: Send + Sync {
    async fn view_caller(&self) -> Result<ViewCaller, String>;
}

/// Is `name` one of the seventeen mutations of the frontend, or one of the sixteen the rule names and refuses by name (decision 1:
/// every `delete*`, the singular `createViewField` / `createViewGroup` / `updateViewGroup`, the view field groups,
/// `upsertViewWidget`)? Either way the document is a view write: served, or refused by name, and never forwarded - the reference is
/// not to learn of it, and a refusal that nothing changed is no reason to mark the stored state stale.
pub(super) fn is_view_mutation(name: &str) -> bool {
    let rules = Rules::embedded();
    rules
        .str_list("frontend_mutations")
        .iter()
        .any(|m| m == name)
        || rules
            .get("unsupported_mutations")
            .and_then(Value::as_object)
            .is_some_and(|m| m.contains_key(name))
}

/// Ids, the time and hash tokens of a write: uuids and the clock.
struct Made;

impl Source for Made {
    fn id(&mut self) -> String {
        Uuid::new_v4().to_string()
    }
    fn now(&mut self) -> String {
        millis_stamp()
    }
    fn token(&mut self) -> String {
        Uuid::new_v4().to_string()
    }
}

/// An instant as the reference writes it: `2026-11-22T06:07:45.388Z`.
fn millis_stamp() -> String {
    let t = super::timestamp();
    // `2026-11-22T06:07:45.388123Z` -> `2026-11-22T06:07:45.388Z`
    match (t.get(..23), t.ends_with('Z')) {
        (Some(head), true) => format!("{head}Z"),
        _ => t,
    }
}

/// A refusal by name: never a guess about what the reference does.
fn by_name(why: impl AsRef<str>) -> StateVerdict {
    info!(why = %why.as_ref(), "refused: a view write is not served");
    StateVerdict::Refused(refusal(why.as_ref()))
}

impl StateServing {
    /// A request whose root fields include one of the seventeen view mutations (`top` is every root field, resolved through
    /// fragments, in order; `in_fragment`: a fragment stands at the root of the operation).
    pub(super) async fn view_write(
        self: &Arc<Self>,
        query: &str,
        operation_name: Option<&str>,
        variables: &Value,
        top: &[String],
        in_fragment: bool,
        callers: Option<&dyn Callers>,
    ) -> StateVerdict {
        if top.len() != 1 {
            let all = top.iter().all(|n| is_view_mutation(n));
            return by_name(if all {
                format!(
                    "a document with {} view mutations ({}) is not served: one view mutation per document",
                    top.len(),
                    top.join(", ")
                )
            } else {
                format!(
                    "a document that mixes a view mutation with anything else is not served ({})",
                    top.join(", ")
                )
            });
        }
        if in_fragment {
            return by_name(format!(
                "{}: a view mutation inside a fragment at the root of the document is not served; the recordings show it only as the one root field of the operation",
                top.join(", ")
            ));
        }
        let Some(callers) = callers else {
            return by_name(
                "a view write needs native identity and native writes (ECK_CRM_NATIVE_IDENTITY=on, ECK_CRM_NATIVE_WRITES=on): without them nobody is known to be asking, and view writes are never served unchecked",
            );
        };
        let who = match callers.view_caller().await {
            Ok(w) => w,
            Err(why) => return by_name(format!("view writes are refused to this caller: {why}")),
        };
        // the write runs to its end whatever the client does
        let this = self.clone();
        let (query, operation_name, variables) = (
            query.to_owned(),
            operation_name.map(str::to_owned),
            variables.clone(),
        );
        match tokio::spawn(async move {
            this.run_view_write(&query, operation_name.as_deref(), &variables, &who)
                .await
        })
        .await
        {
            Ok(verdict) => verdict,
            Err(e) => {
                warn!(error = %e, "a view write stopped unexpectedly");
                by_name("the view write stopped unexpectedly; see the gateway's log")
            }
        }
    }

    async fn run_view_write(
        &self,
        query: &str,
        operation_name: Option<&str>,
        variables: &Value,
        who: &ViewCaller,
    ) -> StateVerdict {
        let Ok(doc) = parse(query) else {
            return by_name("the document does not parse");
        };
        let Ok(op) = pick_operation(&doc, operation_name) else {
            return by_name("the operation of the document cannot be chosen");
        };
        let Some(mutation_type) = self.schema.mutation.as_deref() else {
            return by_name("the schema has no mutation type");
        };
        let roots =
            match collect_fields(&self.schema, &op.fragments, &[op.selection], mutation_type) {
                Ok(r) => r,
                Err(r) => return by_name(format!("the document is not served: {r}")),
            };
        let [root] = roots.as_slice() else {
            return by_name("a view write is one root field");
        };
        let name = root.name.clone();
        // the rule takes the variables by the name of the argument they are passed to: `name: $name`
        for (argument, value) in &root.field.arguments {
            match value {
                gql::Value::Variable(v) if v == argument => {}
                _ => {
                    return by_name(format!(
                    "{name}: the argument {argument} is not passed as the variable ${argument}; \
                         the rule was observed only with variables of the arguments' names"
                ))
                }
            }
        }
        let vars = match effective_variables(&op, variables) {
            Ok(m) => Value::Object(m),
            Err(r) => return by_name(format!("the variables are not served: {r}")),
        };
        let Some(field_def) = self.schema.field(mutation_type, &name) else {
            return by_name(format!("{name} is not a mutation of the schema"));
        };

        for attempt in 1..=MAX_ATTEMPTS {
            let _one_at_a_time = self.writing.lock().await;
            let current = match self.current_marked().await {
                Ok(c) => c,
                Err(e) => {
                    return by_name(format!("the stored workspace state cannot be read: {e}"))
                }
            };
            if let Some(s) = &current.stale {
                return by_name(format!(
                    "the stored workspace state is stale since {}: {}",
                    s.at, s.reason
                ));
            }
            let Some(application_id) = current.state.views.custom_application_id.clone() else {
                return by_name(
                    "the stored state does not know the workspace's own application, which a new view is made under",
                );
            };
            let context = Context {
                workspace_id: who.workspace_id.clone(),
                application_id,
            };
            let caller = Caller {
                kind: who.kind,
                user_workspace_id: who.user_workspace_id.clone(),
                flags: who.flags.clone(),
            };
            let readable = |object: &str| who.readable_objects.contains(object);
            let written = match current.state.write(
                Rules::embedded(),
                &caller,
                &context,
                &readable,
                Mutation {
                    name: &name,
                    variables: &vars,
                },
                &mut Made,
            ) {
                Ok(w) => w,
                Err(e) => {
                    return by_name(format!(
                        "{name}: the effects do not fit the stored state: {e}"
                    ))
                }
            };
            let (next, effects) = match written {
                // the rule's words, as the reference answers; nothing is written, no store call
                Written::Refused(r) => {
                    info!(mutation = %name, clause = %r.key, "a view write refused as the reference refuses it");
                    return StateVerdict::Reply {
                        status: r.status,
                        body: r.body,
                    };
                }
                Written::Unsupported(u) => {
                    return by_name(format!("{name}: {} ({})", u.detail, u.code));
                }
                Written::Applied { state, effects } => (*state, effects),
            };
            // the answer first: a selection the answer cannot satisfy is a refusal, never a write that cannot be answered
            let answer = match self.project(
                &op.fragments,
                &field_def.ty,
                &root.selections,
                &effects.answer,
            ) {
                Ok(a) => a,
                Err(why) => return by_name(format!("{name}: {why}")),
            };
            let body = json!({ "data": { name.clone(): answer } });
            if effects.puts.is_empty()
                && effects.removes.is_empty()
                && effects.hash_moves.is_empty()
            {
                // nothing changes (an update of nothing): no row, no event, no hash, no store call
                return StateVerdict::Reply { status: 200, body };
            }
            if next.revision != current.revision + 1 {
                return by_name(format!(
                    "{name}: the state after the write is at revision {}, expected {}",
                    next.revision,
                    current.revision + 1
                ));
            }
            let change = match change_of(&next, &effects, &current.generation, current.revision) {
                Ok(c) => c,
                Err(why) => return by_name(format!("{name}: {why}")),
            };
            match self.store.write_state_change(change).await {
                Ok(written) => {
                    info!(
                        mutation = %name,
                        revision = written.revision,
                        events = written.last_seq - written.first_seq + 1,
                        "a view write committed"
                    );
                    self.swap(&current.generation, next).await;
                    self.publish(&who.workspace_id, &effects);
                    return StateVerdict::Reply { status: 200, body };
                }
                Err(StateWriteError::Moved(why)) => {
                    info!(mutation = %name, attempt, %why, "the stored state moved: read again, the rule applied again");
                    continue;
                }
                Err(StateWriteError::Fault(e)) => {
                    warn!(mutation = %name, error = %e, "the store could not write a view change; the state in memory is as it was");
                    return by_name(format!("{name}: the store could not write the change: {e}"));
                }
            }
        }
        by_name(format!(
            "{name}: the stored state moved {MAX_ATTEMPTS} times while the write was made; it is refused, not guessed"
        ))
    }

    /// The in-memory state after a committed write: the new one, unless an import (another generation) or a reload that
    /// already saw this revision has replaced it.
    async fn swap(&self, generation: &str, next: State) {
        let mut loaded = self.loaded.write().await;
        let newer = loaded
            .as_ref()
            .is_none_or(|l| l.generation == generation && l.revision < next.revision);
        if newer {
            *loaded = Some(super::Loaded {
                generation: generation.to_owned(),
                revision: next.revision,
                state: Arc::new(next),
            });
        }
    }

    /// The write's frames, in order, to every open stream of the workspace.
    fn publish(&self, workspace: &str, effects: &Effects) {
        let Some(streams) = self.streams.get() else {
            return;
        };
        let frames: Vec<Value> = effects
            .frames
            .iter()
            .map(|events| Value::Array(events.iter().map(|e| e.to_value()).collect()))
            .collect();
        let sent = streams.publish(workspace, &frames);
        info!(
            frames = frames.len(),
            delivered = sent.delivered,
            closed = sent.closed,
            "the frames of a view write published"
        );
    }

    /// The answer of a mutation through the selection of the request, in the order of the selection. A field the selection
    /// asks and the answer does not hold is an error (refused by name), never `null`.
    fn project<'d>(
        &self,
        fragments: &HashMap<&'d str, &'d crm_state::query::FragDef>,
        ty: &TypeRef,
        sels: &[&'d Sel],
        value: &Value,
    ) -> Result<Value, String> {
        match ty {
            TypeRef::NonNull(t) => self.project(fragments, t, sels, value),
            _ if value.is_null() => Ok(Value::Null),
            TypeRef::List(t) => {
                let items = value.as_array().ok_or_else(|| {
                    format!("a list of {} is answered as something else", t.render())
                })?;
                items
                    .iter()
                    .map(|i| self.project(fragments, t, sels, i))
                    .collect::<Result<Vec<_>, _>>()
                    .map(Value::Array)
            }
            TypeRef::Named(name) => {
                let kind = self
                    .schema
                    .kind(name)
                    .ok_or_else(|| format!("the answer's type {name} is not in the schema"))?;
                if !kind.is_composite() {
                    return Ok(value.clone());
                }
                if kind != Kind::Object {
                    return Err(format!(
                        "the answer's type {name} is abstract: a selection below it was not observed"
                    ));
                }
                let object = value
                    .as_object()
                    .ok_or_else(|| format!("an object of {name} is answered as something else"))?;
                let collected = collect_fields(&self.schema, fragments, sels, name)
                    .map_err(|r| r.to_string())?;
                let mut out = Map::new();
                for c in collected {
                    if c.name == "__typename" {
                        out.insert("__typename".into(), Value::String(name.clone()));
                        continue;
                    }
                    let def = self
                        .schema
                        .field(name, &c.name)
                        .ok_or_else(|| format!("{name} has no field {}", c.name))?;
                    if !c.field.arguments.is_empty() {
                        return Err(format!("{name}.{} is selected with arguments", c.name));
                    }
                    let raw = object.get(&c.name).ok_or_else(|| {
                        format!(
                            "the selection asks {name}.{}, which the answer does not hold (a key the imported rows lack?)",
                            c.name
                        )
                    })?;
                    out.insert(
                        c.name.clone(),
                        self.project(fragments, &def.ty, &c.selections, raw)?,
                    );
                }
                Ok(Value::Object(out))
            }
        }
    }
}

/// The change the store takes, from the state after the write and the rule's effects.
fn change_of(
    next: &State,
    effects: &Effects,
    generation: &str,
    expect_revision: u64,
) -> Result<StateChange, String> {
    let mut put_rows: Vec<StoredViewRow> = Vec::new();
    for row in &effects.puts {
        let key = (row.kind(), row.id().to_string());
        let Some(held) = next.views.rows.get(&key) else {
            return Err(format!(
                "the row {}/{} is put and not in the state after the write",
                row.kind().name(),
                row.id()
            ));
        };
        if put_rows
            .iter()
            .any(|p| p.kind == row.kind().name() && p.id == row.id())
        {
            continue;
        }
        let mut m = match held.row.to_value() {
            Value::Object(m) => m,
            _ => return Err("a view row is not an object".into()),
        };
        for k in &held.absent {
            m.remove(k);
        }
        put_rows.push(StoredViewRow {
            kind: row.kind().name().to_string(),
            id: row.id().to_string(),
            ord: held.ord,
            text: Value::Object(m).to_string(),
        });
    }
    let mut remove_rows = Vec::new();
    let mut remove_entities = Vec::new();
    for (kind, id) in &effects.removes {
        if put_rows
            .iter()
            .any(|p| p.kind == kind.name() && &p.id == id)
        {
            // taken out and put back in one write: a change of that row, not a removal
            continue;
        }
        if *kind == crm_views::Kind::ViewFieldGroup {
            remove_entities.push(("ViewFieldGroup".to_string(), id.clone()));
        } else {
            remove_rows.push((kind.name().to_string(), id.clone()));
        }
    }
    Ok(StateChange {
        expect_generation: generation.to_owned(),
        expect_revision,
        put_rows,
        remove_rows,
        remove_entities,
        hashes: next.hashes.clone(),
        control: StoredControl {
            revision: next.revision,
            next_ord: next.views.next_ord,
            custom_application_id: next.views.custom_application_id.clone(),
            field_group_order: next
                .views
                .field_group_order
                .iter()
                .map(|(v, g)| (v.clone(), g.clone()))
                .collect(),
        },
        view_rows: next.views.rows.len() as u64,
        at: super::timestamp(),
    })
}
