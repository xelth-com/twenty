//! View writes (WP-064 stage 2b-2): a `POST /metadata` whose only root field is one of the seventeen view mutations of the
//! frontend becomes a write of the stored workspace state. The four mutations of the navigation menu (WP-075) go the same way, by
//! the rule of `crm_views::navigation`; what is said of a view write below holds for them.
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
use std::sync::atomic::Ordering;
use std::sync::Arc;

use async_trait::async_trait;
use crm_state::locale::Language;
use crm_state::navigation::{Viewer, IDENTIFIER, TYPE as MENU_ITEM};
use crm_state::norm::State;
use crm_state::query::{collect_aliased, parse, pick_operation, Sel};
use crm_state::schema::{Kind, TypeRef};
use crm_state::viewstate::{StoredControl, StoredViewRow, Written};
use crm_store::{StateChange, StateChangeWritten, StateWriteError};
use crm_views::{navigation, Caller, CallerKind, Context, Effects, Mutation, Rules, Source};
use graphql_parser::query as gql;
use serde_json::{json, Map, Value};
use tokio::sync::OwnedMutexGuard;
use tracing::{info, warn};
use uuid::Uuid;

use super::settled::{not_written, perhaps_written, Unsettled};
use super::{identifiers, Current, Frames, StateServing, StateVerdict};
use crate::native::refusal;

/// The deepest selection below a view mutation that is served (WP-064 stage 5, part A): objects, fragments and inline fragments
/// each count one level. The recorded documents are a few levels deep; a deeper one is refused by name.
pub const MAX_SELECTION_DEPTH: usize = 24;

/// What the selection check has done: the (fragment, type, depth) triples checked, and those being checked (a cycle).
#[derive(Default)]
struct Seen<'d> {
    checked: std::collections::HashSet<(&'d str, String, usize)>,
    entering: Vec<(&'d str, String, usize)>,
}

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
    /// By the state the answer is made from: a view write asks again in every attempt.
    async fn view_caller(&self, current: &Current) -> Result<ViewCaller, String>;

    /// Whether the writes of this caller are served at all.
    fn writes(&self) -> bool {
        true
    }

    /// Who acts, as the events of the records name it.
    async fn actor(&self, _current: &Current) -> Result<Value, String> {
        Err("nobody says who acts".into())
    }

    /// Who the navigation menu is read for.
    async fn viewer(&self, current: &Current) -> Result<Viewer, String> {
        let who = self.view_caller(current).await?;
        Ok(who.user_workspace_id.map_or(Viewer::Key, Viewer::User))
    }

    /// The permission flags the caller holds as the reference has them, with those this server answers off (WP-100). Computed at
    /// every call, by the state the answer is made from: a right is there, and gone, from the next request on.
    async fn flags_held(&self, _current: &Current) -> Result<BTreeSet<String>, String> {
        Err("what the caller may read of the settings is not known".into())
    }

    /// The answer to a read of records (the body of a `POST /graphql`): as this caller, or as nobody in particular.
    async fn records(
        &self,
        _current: &Current,
        _body: &Value,
        _as_caller: bool,
    ) -> Result<Value, String> {
        Err("the records are not served natively".into())
    }
}

/// Is `name` one of the seventeen mutations of the frontend, or one of the sixteen the rule names and refuses by name (decision 1:
/// every `delete*`, the singular `createViewField` / `createViewGroup` / `updateViewGroup`, the view field groups,
/// `upsertViewWidget`)? Either way the document is a view write: served, or refused by name, and never forwarded - the reference is
/// not to learn of it, and a refusal that nothing changed is no reason to mark the stored state stale.
///
/// The mutations of the navigation menu too: the four, and the three of one item, which the frontend does not send.
pub(super) fn is_view_mutation(name: &str) -> bool {
    view_mutation(name).is_some()
}

/// A mutation of views or of the menu: `Ok` with the condition it is served under, `Err` with the words it is refused by name with.
pub(crate) fn view_mutation(name: &str) -> Option<Result<&'static str, String>> {
    if is_navigation_mutation(name) {
        return Some(Ok(MENU_WRITE_CONDITION));
    }
    if ONE_ITEM.contains(&name) {
        return Some(Err(one_item_words(name)));
    }
    let rules = Rules::embedded();
    if rules
        .str_list("frontend_mutations")
        .iter()
        .any(|m| m == name)
    {
        return Some(Ok(VIEW_WRITE_CONDITION));
    }
    if !rules
        .get("unsupported_mutations")
        .and_then(Value::as_object)?
        .contains_key(name)
    {
        return None;
    }
    let refused = crm_views::coerce::arguments(rules, name, &json!({}));
    Some(match refused {
        Err(crm_views::rules::Stop::Unsupported(u)) => Err(unsupported_words(name, &u)),
        _ => Ok(VIEW_WRITE_CONDITION),
    })
}

const ONE_ITEM: [&str; 3] = [
    "createNavigationMenuItem",
    "updateNavigationMenuItem",
    "deleteNavigationMenuItem",
];

fn is_navigation_mutation(name: &str) -> bool {
    navigation::MUTATIONS.contains(&name)
}

fn rules_of(name: &str) -> &'static Rules {
    if is_navigation_mutation(name) {
        navigation::rules()
    } else {
        Rules::embedded()
    }
}

/// The one alias of the recorded documents below a mutation: the fragment of the menu asks a field under its old name.
const RECORDED_ALIAS: (&str, &str, &str) = (MENU_ITEM, "inboxChannelId", "agentChatChannelId");

fn one_item_words(name: &str) -> String {
    format!("{name} is not served: the frontend writes navigation menu items with the mutations of many")
}

fn unsupported_words(name: &str, why: &crm_views::Unsupported) -> String {
    format!("{name}: {} ({})", why.detail, why.code)
}

/// What of the seventeen served view mutations is served.
pub const VIEW_WRITE_CONDITION: &str = "in the shapes the reference was recorded in, one per document, on a table or board view of the workspace; anything else is refused by name";

/// What of the four mutations of the menu is served.
const MENU_WRITE_CONDITION: &str = "in the documents the reference was recorded with; an inbox channel, a workflow or an agent as the target, and links and conditions the recordings do not show, are refused by name";

/// Ids, the time and hash tokens of a write: uuids and the clock.
pub(super) struct Made;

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
    #[allow(clippy::too_many_arguments)]
    pub(super) async fn view_write(
        self: &Arc<Self>,
        query: &str,
        operation_name: Option<&str>,
        variables: &Value,
        top: &[String],
        in_fragment: bool,
        callers: Option<&dyn Callers>,
        locale: &str,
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
        if let Some(name) = top.iter().find(|n| ONE_ITEM.contains(&n.as_str())) {
            return by_name(one_item_words(name));
        }
        let Some(callers) = callers.filter(|c| c.writes()) else {
            return by_name(
                "a view write needs native identity and native writes (ECK_CRM_NATIVE_IDENTITY=on, ECK_CRM_NATIVE_WRITES=on): without them nobody is known to be asking, and view writes are never served unchecked",
            );
        };
        self.run_view_write(query, operation_name, variables, callers, locale)
            .await
    }

    /// The write, attempt by attempt. Each attempt takes the lock, then reads the state, computes **who asks** from it (the
    /// caller's permissions are those of this moment, never of an earlier attempt: WP-064 stage 3, part E) and applies the rule; the
    /// commit, the swap and the queueing of the frames run in a task of their own that holds the lock to its end, so a client that goes away
    /// after the commit does not leave it unannounced, and before it leaves nothing behind.
    async fn run_view_write(
        self: &Arc<Self>,
        query: &str,
        operation_name: Option<&str>,
        variables: &Value,
        callers: &dyn Callers,
        locale: &str,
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
        // only the document the recordings show is served; the rule receives the bound arguments, never the variable map
        let (root, vars) = match observed_document(&doc, variables) {
            Ok(r) => r,
            Err(why) => return by_name(why),
        };
        let name = root.name.clone();
        let root_selections: Vec<&Sel> = if root.selection_set.items.is_empty() {
            Vec::new()
        } else {
            vec![&root.selection_set]
        };
        let Some(field_def) = self.schema.field(mutation_type, &name) else {
            return by_name(format!("{name} is not a mutation of the schema"));
        };
        // the response selection is validated against the schema before any rule is applied (WP-064 stage 4, part A): a
        // document the reference rejects at validation is never written
        if let Err(why) =
            self.validate_selection(&op.fragments, &field_def.ty, &root_selections, &name)
        {
            return by_name(format!("{name}: the selection is not valid: {why}"));
        }

        for attempt in 1..=MAX_ATTEMPTS {
            let one_at_a_time = self.writing.clone().lock_owned().await;
            let current = match self.current().await {
                Ok(c) => c,
                Err(e) => {
                    return by_name(format!("the stored workspace state cannot be read: {e}"))
                }
            };
            if let Err(why) = current.fresh() {
                return by_name(why);
            }
            #[cfg(feature = "test-hooks")]
            self.at(super::ReadStage::Taken).await;
            let who = match callers.view_caller(&current).await {
                Ok(w) => w,
                Err(why) => {
                    return by_name(format!("view writes are refused to this caller: {why}"))
                }
            };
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
            let mutation = Mutation {
                name: &name,
                variables: &vars,
            };
            let rules = rules_of(&name);
            let written = if is_navigation_mutation(&name) {
                current
                    .state
                    .write_navigation(rules, &caller, &context, mutation, &mut Made)
            } else {
                current
                    .state
                    .write(rules, &caller, &context, &readable, mutation, &mut Made)
            };
            let written = match written {
                Ok(w) => w,
                Err(e) => {
                    return by_name(format!(
                        "{name}: the effects do not fit the stored state: {e}"
                    ))
                }
            };
            let (next, mut effects) = match written {
                // the rule's words, as the reference answers; nothing is written, no store call
                Written::Refused(r) => {
                    info!(mutation = %name, clause = %r.key, "a view write refused as the reference refuses it");
                    return StateVerdict::Reply {
                        status: r.status,
                        body: r.body,
                    };
                }
                Written::Unsupported(u) => {
                    return by_name(unsupported_words(&name, &u));
                }
                Written::Applied { state, effects } => (*state, effects),
            };
            if is_navigation_mutation(&name) {
                if let Err(why) = identify(&current, &next, &mut effects, callers).await {
                    // the records may be ahead of this state
                    if matches!(self.newer_than(&current, true).await, Ok(Some(_))) {
                        continue;
                    }
                    return by_name(format!("{name}: {why}"));
                }
            }
            // the answer first: a selection the answer cannot satisfy is a refusal, never a write that cannot be answered
            let texts = match self.texts_of(&current, locale).await {
                Ok(t) => t,
                Err(why) => return by_name(format!("{name}: {why}")),
            };
            let mut answer = effects.answer.clone();
            if let Err(why) = self.speak(
                &super::language(texts.as_deref()),
                [&next, &current.state],
                &field_def.ty,
                &mut answer,
            ) {
                return by_name(format!("{name}: {why}"));
            }
            let answer = match self.project(&op.fragments, &field_def.ty, &root_selections, &answer)
            {
                Ok(a) => a,
                Err(why) => return by_name(format!("{name}: {why}")),
            };
            let body = json!({ "data": { name.clone(): answer } });
            if effects.puts.is_empty()
                && effects.removes.is_empty()
                && effects.hash_moves.is_empty()
            {
                // nothing changes (an update of nothing): no row, no event, no hash. The answer to a write of the menu shows records.
                if is_navigation_mutation(&name) {
                    match self.newer_than(&current, true).await {
                        Ok(None) => {}
                        Ok(Some(_)) => continue,
                        Err(e) => {
                            return by_name(format!(
                                "the stored workspace state cannot be read: {e}"
                            ))
                        }
                    }
                }
                return StateVerdict::Reply { status: 200, body };
            }
            if next.revision != current.revision + 1 {
                return by_name(format!(
                    "{name}: the state after the write is at revision {}, expected {}",
                    next.revision,
                    current.revision + 1
                ));
            }
            let committed = match self
                .commit(
                    one_at_a_time,
                    &current,
                    next,
                    effects,
                    who.workspace_id.clone(),
                )
                .await
            {
                Ok(c) => c,
                Err(why) => return by_name(format!("{name}: {why}")),
            };
            match committed {
                Ok(written) => {
                    info!(
                        mutation = %name,
                        revision = written.revision,
                        events = written.last_seq - written.first_seq + 1,
                        "a view write committed"
                    );
                    return StateVerdict::Reply { status: 200, body };
                }
                Err(StateWriteError::Moved(why)) => {
                    info!(mutation = %name, attempt, %why, "the stored state moved: read again, the rule applied again");
                    continue;
                }
                Err(StateWriteError::Fault(e)) => {
                    warn!(mutation = %name, error = %e, "the store could not write a view change; the state in memory is as it was");
                    return StateVerdict::Refused(not_written(e));
                }
                Err(StateWriteError::Unknown(why)) => {
                    warn!(mutation = %name, %why, "the outcome of a view write is unknown: the state in memory is dropped and the workspace's streams are closed");
                    return StateVerdict::Refused(perhaps_written(why));
                }
            }
        }
        info!(mutation = %name, "refused: the stored state moved in every attempt");
        StateVerdict::Refused(Unsettled::Moved.refusal())
    }

    /// The store's write, the swap and the queueing of the frames, in a task of its own that holds the lock to its end. `Err`:
    /// the change could not be made.
    pub(super) async fn commit(
        self: &Arc<Self>,
        held: OwnedMutexGuard<()>,
        current: &Current,
        next: State,
        effects: Effects,
        workspace: String,
    ) -> Result<Result<StateChangeWritten, StateWriteError>, String> {
        let change = change_of(&next, &effects, &current.generation, current.revision)?;
        let this = self.clone();
        let before = current.clone();
        let after = Current {
            generation: current.generation.clone(),
            revision: next.revision,
            model_revision: current.model_revision,
            state: Arc::new(next),
            snapshot: current.snapshot.clone(),
            beside: current.beside.clone(),
            stale: None,
        };
        let of = workspace.clone();
        let task = tokio::spawn(async move {
            let _held = held;
            let written = this.store.write_state_change(change).await;
            match &written {
                Ok(_) => {
                    this.swap(before.revision, &after).await;
                    let frames = Frames::Views(effects.frames);
                    this.publish(&workspace, frames, before, after);
                }
                Err(StateWriteError::Unknown(_)) => this.forget(&workspace).await,
                Err(_) => {}
            }
            written
        });
        match task.await {
            Ok(written) => Ok(written),
            Err(error) => {
                warn!(%error, "a view write stopped unexpectedly");
                self.forget(&of).await;
                Ok(Err(StateWriteError::Unknown(
                    "the write stopped unexpectedly; see the gateway's log".into(),
                )))
            }
        }
    }

    /// Nobody may keep a view of a state that may be wrong: the state in memory is dropped (the next read loads it from the store) and
    /// every stream of the workspace is closed (its client reads again).
    pub(super) async fn forget(&self, workspace: &str) {
        *self.loaded.write().await = None;
        self.cuts.fetch_add(1, Ordering::SeqCst);
        if let Some(streams) = self.streams.get() {
            streams.close_workspace(workspace);
        }
    }

    /// The in-memory state after a committed write: the new one in the place of the one it was made from. Another one there is an
    /// import's or a reload's that saw this write; an empty place was emptied so that the store is read.
    pub(super) async fn swap(&self, made_from: u64, next: &Current) {
        let mut loaded = self.loaded.write().await;
        if let Some(held) = loaded.as_mut() {
            if held.generation == next.generation && held.revision == made_from {
                held.revision = next.revision;
                held.model_revision = next.model_revision;
                held.state = next.state.clone();
                held.snapshot = next.snapshot.clone();
                held.beside = next.beside.clone();
            }
        }
    }

    /// The write's frames, in order, to every open stream of the workspace, [`FRAME_DELAY`](super::FRAME_DELAY) after the
    /// commit. One task hands them over: the frames of two writes keep the order of the writes.
    ///
    /// A stream receives them in the language it was opened in; one whose language they cannot be told in is closed, so that its client
    /// reads the state again.
    pub(super) fn publish(
        self: &Arc<Self>,
        workspace: &str,
        frames: Frames,
        before: Current,
        after: Current,
    ) {
        let Some(streams) = self.streams.get() else {
            return;
        };
        let queue = self.frames.get_or_init(|| {
            let (queue, mut queued) = tokio::sync::mpsc::unbounded_channel::<super::DueFrames>();
            let (streams, cuts) = (streams.clone(), self.cuts.clone());
            let serving = Arc::downgrade(self);
            tokio::spawn(async move {
                while let Some(next) = queued.recv().await {
                    tokio::time::sleep_until(next.due).await;
                    if next.cut != cuts.load(Ordering::SeqCst) {
                        continue;
                    }
                    let events = match &next.frames {
                        Frames::Views(events) => events,
                        Frames::Model(events) => {
                            // in another language they were not observed: those streams are closed
                            let sent = streams.publish_owned(&next.workspace, events);
                            info!(
                                frames = events.len(),
                                delivered = sent.delivered,
                                closed = sent.closed,
                                "the frames of a change of the model published"
                            );
                            continue;
                        }
                    };
                    let mut spoken = HashMap::new();
                    for locale in streams.locales_of(&next.workspace) {
                        let Some(serving) = serving.upgrade() else {
                            return;
                        };
                        match serving.frames_in(&next, events, &locale).await {
                            Ok(frames) => {
                                spoken.insert(locale, frames);
                            }
                            Err(why) => {
                                info!(%locale, %why, "frames that cannot be told in this language: its streams are closed")
                            }
                        }
                    }
                    let sent = streams.publish_events(&next.workspace, events, &spoken);
                    info!(
                        frames = events.len(),
                        delivered = sent.delivered,
                        closed = sent.closed,
                        "the frames of a view write published"
                    );
                }
            });
            queue
        });
        let _ = queue.send(super::DueFrames {
            due: tokio::time::Instant::now() + super::FRAME_DELAY,
            cut: self.cuts.load(Ordering::SeqCst),
            workspace: workspace.to_owned(),
            frames,
            before,
            after,
        });
    }

    /// The answer of a write in the caller's language: every translated field of an entity in it, by the first of `states` that holds the
    /// entity (the state after the write; the one before for what the write removed).
    fn speak(
        &self,
        language: &Language<'_>,
        states: [&State; 2],
        ty: &TypeRef,
        value: &mut Value,
    ) -> Result<(), crm_state::Refusal> {
        let name = match ty {
            TypeRef::NonNull(t) => return self.speak(language, states, t, value),
            TypeRef::List(t) => {
                for item in value.as_array_mut().into_iter().flatten() {
                    self.speak(language, states, t, item)?;
                }
                return Ok(());
            }
            TypeRef::Named(name) => name,
        };
        let Some(object) = value.as_object_mut() else {
            return Ok(());
        };
        let id = object.get("id").and_then(Value::as_str).map(str::to_owned);
        for (field, held) in object.iter_mut() {
            if !self.config.is_translated(name, field) {
                if let Some(def) = self.schema.field(name, field) {
                    self.speak(language, states, &def.ty, held)?;
                }
                continue;
            }
            let Some(id) = &id else {
                return Err(crm_state::Refusal::new(
                    "locale",
                    format!("the answer holds {name}.{field} and no id to translate it by"),
                ));
            };
            let [after, before] = states;
            let gone = name == "View" && after.views.get(crm_views::Kind::View, id).is_none();
            let state = if gone { before } else { after };
            if let Some(shown) = language.shown(&self.config, state, name, id, field, held)? {
                *held = shown;
            }
        }
        Ok(())
    }

    /// The frames of a write in another language than English, as the reference's show them: `before.name` and `after.name` of a view (its
    /// placeholders left as written) and of a menu item are translated, `diff` is not. What no run showed is an `Err`.
    async fn frames_in(
        &self,
        due: &super::DueFrames,
        events: &[Vec<crm_views::Event>],
        locale: &str,
    ) -> Result<Vec<Vec<crm_views::Event>>, String> {
        let texts = self
            .texts_of(&due.after, locale)
            .await
            .map_err(|r| r.to_string())?;
        let language = super::language(texts.as_deref());
        let mut frames = events.to_vec();
        for event in frames.iter_mut().flatten() {
            for (side, state) in [
                (&mut event.before, &due.before.state),
                (&mut event.after, &due.after.state),
            ] {
                let Some(Value::String(name)) = side.as_mut().and_then(|row| row.get_mut("name"))
                else {
                    continue;
                };
                match event.kind {
                    crm_views::Kind::View => {
                        *name = language
                            .frame_name(state, &event.record_id, name)
                            .map_err(|r| r.to_string())?;
                    }
                    crm_views::Kind::NavigationMenuItem => {
                        *name = language
                            .menu_name(&event.record_id, name)
                            .map_err(|r| r.to_string())?;
                    }
                    crm_views::Kind::ViewFieldGroup => {
                        return Err(format!(
                            "the name of a {} in a frame was not observed",
                            event.kind.name()
                        ))
                    }
                    _ => {}
                }
            }
        }
        Ok(frames)
    }

    /// The selection of a field of type `ty` (`sels`, its selection sets) as GraphQL validation sees it: a composite type has a
    /// selection, a scalar or an enum has none; every selected field exists on its type, `__typename` included and with no
    /// selection of its own; a fragment exists and can apply to the type; at every level, through fragments. No argument,
    /// alias or directive below the root (none was observed). `at` names the place for the refusal.
    ///
    /// Bounded work (WP-064 stage 5, part A): a named fragment is checked once per type and depth and the result reused, so a
    /// document whose fragments share descendants costs no more than its fragments times the depth; a fragment met again while
    /// it is being checked is a cycle and refused; a selection nested deeper than [`MAX_SELECTION_DEPTH`] levels (objects,
    /// fragments and inline fragments each count one) is refused by name.
    fn validate_selection<'d>(
        &self,
        fragments: &HashMap<&'d str, &'d crm_state::query::FragDef>,
        ty: &TypeRef,
        sels: &[&'d Sel],
        at: &str,
    ) -> Result<(), String> {
        let mut seen = Seen::default();
        self.check_field_type(fragments, ty, sels, at, 0, &mut seen)
    }

    /// One field's type and its selection sets (see [`Self::validate_selection`]); `depth` is the depth of the field.
    fn check_field_type<'d>(
        &self,
        fragments: &HashMap<&'d str, &'d crm_state::query::FragDef>,
        ty: &TypeRef,
        sels: &[&'d Sel],
        at: &str,
        depth: usize,
        seen: &mut Seen<'d>,
    ) -> Result<(), String> {
        let name = match ty {
            TypeRef::NonNull(t) | TypeRef::List(t) => {
                return self.check_field_type(fragments, t, sels, at, depth, seen)
            }
            TypeRef::Named(n) => n,
        };
        let kind = self
            .schema
            .kind(name)
            .ok_or_else(|| format!("{at}: the type {name} is not in the schema"))?;
        let has_selection = sels.iter().any(|s| !s.items.is_empty());
        if !kind.is_composite() {
            return if has_selection {
                Err(format!(
                    "{at} is of the type {name}, which has no fields, and is given a selection"
                ))
            } else {
                Ok(())
            };
        }
        if !has_selection {
            return Err(format!("{at} is of the type {name} and has no selection"));
        }
        if kind != Kind::Object {
            return Err(format!(
                "{at}: the type {name} is abstract: a selection below it was not observed"
            ));
        }
        for set in sels {
            self.check_items(fragments, name, set, at, depth + 1, seen)?;
        }
        Ok(())
    }

    /// The items of one selection set of an object of type `name`, at `depth`.
    fn check_items<'d>(
        &self,
        fragments: &HashMap<&'d str, &'d crm_state::query::FragDef>,
        name: &str,
        set: &'d Sel,
        at: &str,
        depth: usize,
        seen: &mut Seen<'d>,
    ) -> Result<(), String> {
        if depth > MAX_SELECTION_DEPTH {
            return Err(format!(
                "{at}: the selection is nested more than {MAX_SELECTION_DEPTH} levels deep, and a deeper one is not served"
            ));
        }
        for item in &set.items {
            match item {
                gql::Selection::Field(f) => {
                    let recorded = f
                        .alias
                        .as_deref()
                        .is_none_or(|alias| (name, alias, f.name.as_str()) == RECORDED_ALIAS);
                    if !recorded || !f.directives.is_empty() || !f.arguments.is_empty() {
                        return Err(format!(
                            "{at}.{}: an alias, a directive or an argument was never observed below a view mutation",
                            f.name
                        ));
                    }
                    let below: Vec<&'d Sel> = if f.selection_set.items.is_empty() {
                        Vec::new()
                    } else {
                        vec![&f.selection_set]
                    };
                    let place = format!("{at}.{}", f.name);
                    if f.name == "__typename" {
                        if !below.is_empty() {
                            return Err(format!("{place} is given a selection"));
                        }
                        continue;
                    }
                    let def = self
                        .schema
                        .field(name, &f.name)
                        .ok_or_else(|| format!("{name} has no field {}", f.name))?;
                    self.check_field_type(fragments, &def.ty, &below, &place, depth, seen)?;
                }
                gql::Selection::FragmentSpread(sp) => {
                    if !sp.directives.is_empty() {
                        return Err(format!(
                            "a directive on the fragment spread {}",
                            sp.fragment_name
                        ));
                    }
                    let frag = fragments.get(sp.fragment_name.as_str()).ok_or_else(|| {
                        format!("the fragment {} is not defined", sp.fragment_name)
                    })?;
                    let gql::TypeCondition::On(on) = &frag.type_condition;
                    if !self.schema.applies(on, name) {
                        return Err(format!(
                            "the fragment {} on {on} is spread inside {name}, where it can never apply",
                            frag.name
                        ));
                    }
                    if !frag.directives.is_empty() {
                        return Err(format!("a directive on the fragment {}", frag.name));
                    }
                    let key = (frag.name.as_str(), name.to_string(), depth);
                    if seen.checked.contains(&key) {
                        continue;
                    }
                    if seen
                        .entering
                        .iter()
                        .any(|(f, t, _)| *f == key.0 && *t == key.1)
                    {
                        return Err(format!("the fragment {} contains itself", frag.name));
                    }
                    seen.entering.push(key.clone());
                    self.check_items(fragments, name, &frag.selection_set, at, depth + 1, seen)?;
                    seen.entering.pop();
                    seen.checked.insert(key);
                }
                gql::Selection::InlineFragment(inf) => {
                    if !inf.directives.is_empty() {
                        return Err("a directive on an inline fragment".into());
                    }
                    if let Some(gql::TypeCondition::On(on)) = &inf.type_condition {
                        if !self.schema.applies(on, name) {
                            return Err(format!(
                                "an inline fragment on {on} inside {name}, where it can never apply"
                            ));
                        }
                    }
                    self.check_items(fragments, name, &inf.selection_set, at, depth + 1, seen)?;
                }
            }
        }
        Ok(())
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
                let collected = collect_aliased(&self.schema, fragments, sels, name)
                    .map_err(|r| r.to_string())?;
                let mut out = Map::new();
                for c in collected {
                    if c.name == "__typename" {
                        out.insert(c.key, Value::String(name.clone()));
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
                        c.key.clone(),
                        self.project(fragments, &def.ty, &c.selections, raw)?,
                    );
                }
                Ok(Value::Object(out))
            }
        }
    }
}

/// Puts the identifiers of the target records into the answer, as the caller sees them, and into the events.
async fn identify(
    current: &Current,
    next: &State,
    effects: &mut Effects,
    callers: &dyn Callers,
) -> Result<(), String> {
    let of_item = |item: &Value| -> Option<identifiers::Target> {
        let id = |key: &str| item[key].as_str().map(str::to_owned);
        Some((id("targetObjectMetadataId")?, id("targetRecordId")?))
    };
    let answered: BTreeSet<_> = effects
        .answer
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(of_item)
        .collect();
    let told: BTreeSet<_> = effects
        .frames
        .iter()
        .flatten()
        .filter_map(navigation::target_of)
        .collect();
    let shown = identifiers::read(current, next, answered, callers, true).await?;
    let known = identifiers::read(current, next, told, callers, false).await?;
    for item in effects.answer.as_array_mut().into_iter().flatten() {
        item[IDENTIFIER] = of_item(item)
            .and_then(|target| shown.get(&target).cloned())
            .unwrap_or(Value::Null);
    }
    for event in effects.frames.iter_mut().flatten() {
        let identifier = navigation::target_of(event).and_then(|t| known.get(&t).cloned());
        if let (Some(identifier), Some(after)) = (identifier, event.after.as_mut()) {
            after[IDENTIFIER] = identifier;
        }
    }
    Ok(())
}

/// The view mutation of a document **in the shape the recordings show it** (WP-064 stage 3, part B), and the arguments of its
/// root field bound to the request's variables - what the rule receives, never the bare variable map.
///
/// Served: a document of one operation, a mutation with no directive, whose one root selection is the mutation as a plain field
/// (no fragment, no alias, no directive); its variable definitions are, name, type and order, the ones the recordings show for
/// that mutation (`compat/view-rules.json` `mutations.<name>.document`, derived by `derive-view-rules.mjs`), with no default; its
/// arguments are the recorded ones, each bound to the variable of its name, none besides; every fragment the document defines is
/// used. Everything else is a refusal, by name. A mutation the rule refuses whatever its document (the sixteen of
/// `unsupported_mutations`) has no recorded shape and is left to the rule, which refuses it by name as before.
fn observed_document<'d>(
    doc: &'d crm_state::query::Doc,
    variables: &Value,
) -> Result<(&'d crm_state::query::Fld, Value), String> {
    use gql::{Definition, OperationDefinition, Selection};
    let operations: Vec<&OperationDefinition<'static, String>> = doc
        .definitions
        .iter()
        .filter_map(|d| match d {
            Definition::Operation(o) => Some(o),
            Definition::Fragment(_) => None,
        })
        .collect();
    let [OperationDefinition::Mutation(m)] = operations.as_slice() else {
        return Err(format!(
            "a view mutation in a document of {} operations is not served: the recordings show one mutation operation",
            operations.len()
        ));
    };
    let [Selection::Field(root)] = m.selection_set.items.as_slice() else {
        return Err(
            "a view mutation that is not the one plain root field of the operation is not served: the recordings show no other shape"
                .into(),
        );
    };
    let name = root.name.as_str();
    let rules = rules_of(name);
    let Some(shape) = rules.get(&format!("mutations.{name}.document")) else {
        if is_view_mutation(name)
            && !rules
                .str_list("frontend_mutations")
                .iter()
                .any(|m| m == name)
        {
            // one of the sixteen: the rule refuses it by name whatever the document says
            return Ok((root, Value::Object(Map::new())));
        }
        return Err(format!(
            "{name}: no recorded document shows this mutation, so no shape of it is served"
        ));
    };
    if root.alias.is_some() || !root.directives.is_empty() || !m.directives.is_empty() {
        return Err(format!(
            "{name}: an alias or a directive was never observed on a view mutation"
        ));
    }
    let observed: Vec<(String, String)> = shape
        .get("variables")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(|v| {
                    Some((
                        v.get("name")?.as_str()?.to_string(),
                        v.get("type")?.as_str()?.to_string(),
                    ))
                })
                .collect()
        })
        .unwrap_or_default();
    let declared: Vec<(String, String)> = m
        .variable_definitions
        .iter()
        .map(|d| (d.name.clone(), render_type(&d.var_type)))
        .collect();
    if m.variable_definitions
        .iter()
        .any(|d| d.default_value.is_some())
        || declared != observed
    {
        return Err(format!(
            "{name}: the variable definitions ({}) are not the recorded ones ({}); only the observed document is served",
            render_variables(&declared),
            render_variables(&observed)
        ));
    }
    let arguments: Vec<String> = shape
        .get("arguments")
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(|x| x.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default();
    let passed: Vec<&str> = root.arguments.iter().map(|(a, _)| a.as_str()).collect();
    if passed != arguments.iter().map(String::as_str).collect::<Vec<_>>() {
        return Err(format!(
            "{name}: the arguments ({}) are not the recorded ones ({}); only the observed document is served",
            passed.join(", "),
            arguments.join(", ")
        ));
    }
    let supplied = match variables {
        Value::Object(m) => Some(m),
        Value::Null => None,
        _ => return Err("the variables are not an object".into()),
    };
    let mut bound = Map::new();
    for (argument, value) in &root.arguments {
        match value {
            gql::Value::Variable(v) if v == argument => {
                if let Some(x) = supplied.and_then(|s| s.get(v)) {
                    bound.insert(argument.clone(), x.clone());
                }
            }
            _ => {
                return Err(format!(
                    "{name}: the argument {argument} is not passed as the variable ${argument}; the rule was observed only with variables of the arguments' names"
                ))
            }
        }
    }
    let defined: BTreeSet<&str> = doc
        .definitions
        .iter()
        .filter_map(|d| match d {
            Definition::Fragment(f) => Some(f.name.as_str()),
            Definition::Operation(_) => None,
        })
        .collect();
    let used = fragments_used(doc, &root.selection_set);
    if let Some(unused) = defined.iter().find(|f| !used.contains(**f)) {
        return Err(format!(
            "{name}: the fragment {unused} is defined and not used; the reference rejects such a document, and it is not served"
        ));
    }
    Ok((root, Value::Object(bound)))
}

/// A variable's type as the document writes it: `String!`, `[CreateViewFieldInput!]!`.
fn render_type(t: &gql::Type<'static, String>) -> String {
    match t {
        gql::Type::NamedType(n) => n.clone(),
        gql::Type::ListType(t) => format!("[{}]", render_type(t)),
        gql::Type::NonNullType(t) => format!("{}!", render_type(t)),
    }
}

fn render_variables(v: &[(String, String)]) -> String {
    v.iter()
        .map(|(n, t)| format!("${n}: {t}"))
        .collect::<Vec<_>>()
        .join(", ")
}

/// The names of the fragments a selection set uses, through every level and every fragment it enters (iterative).
fn fragments_used<'d>(doc: &'d crm_state::query::Doc, set: &'d Sel) -> BTreeSet<&'d str> {
    use gql::{Definition, Selection};
    let defs: HashMap<&str, &crm_state::query::FragDef> = doc
        .definitions
        .iter()
        .filter_map(|d| match d {
            Definition::Fragment(f) => Some((f.name.as_str(), f)),
            Definition::Operation(_) => None,
        })
        .collect();
    let mut used = BTreeSet::new();
    let mut todo: Vec<&Sel> = vec![set];
    while let Some(s) = todo.pop() {
        for item in &s.items {
            match item {
                Selection::Field(f) => todo.push(&f.selection_set),
                Selection::InlineFragment(i) => todo.push(&i.selection_set),
                Selection::FragmentSpread(sp) => {
                    if let Some(f) = defs.get(sp.fragment_name.as_str()) {
                        if used.insert(f.name.as_str()) {
                            todo.push(&f.selection_set);
                        }
                    }
                }
            }
        }
    }
    used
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
        // the change's own id: the store writes it into the mark in the same transaction, and reads it back when the commit's
        // outcome was not told (WP-064 stage 3, part C)
        id: Uuid::new_v4().to_string(),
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
            named: next.views.named.iter().cloned().collect(),
        },
        view_rows: next.views.rows.len() as u64,
        at: super::timestamp(),
    })
}
