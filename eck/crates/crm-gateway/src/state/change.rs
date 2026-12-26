//! The method that runs a plan (WP-087, 3.2): lock, state, caller, plan, checks, the next snapshot, the answer, commit, swap, frames.
//! Whatever is refused here is refused before the store is called.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use crm_core::model_edit::{records_follow, ModelRefusal, RecordEdit, Rule};
use crm_state::edit::StateEdit;
use crm_state::locale::LocaleTexts;
use crm_state::norm::State;
use crm_state::reader::{check_answer, Reader};
use crm_store::model::{
    touched, ModelChange, ModelChanged, ModelError, ModelExpected, ModelRow, StateRows, Touched,
};
use crm_store::read_state_locales;
use crm_views::Source;
use serde_json::{json, Map, Value};
use tokio::sync::OwnedMutexGuard;
use tracing::{info, warn};
use uuid::Uuid;

use super::model::{Asked, ModelEvent, ModelEventKind, ModelVerdict, Plan, Planned};
use super::settled::{not_written, perhaps_written, Unsettled};
use super::write::{Made, MAX_ATTEMPTS};
use super::{language, rights, snapshot_of, Callers, Current, Frames, StateServing, ViewCaller};
use crate::snapshot::{Beside, WorkspaceSnapshot};
use crate::stream::Owned;

/// Why an attempt ends without the store.
enum Stopped {
    Unsupported(String),
    Store(String),
}

/// A caller's mistake, or what is not served.
fn no<T>(why: impl Into<String>) -> Result<T, Stopped> {
    Err(Stopped::Unsupported(why.into()))
}

fn unsupported(why: impl ToString) -> Stopped {
    Stopped::Unsupported(why.to_string())
}

/// Rule 2 of `docs/upstream/25-identity-and-settings-writes-observed.md`.
fn denied() -> ModelVerdict {
    ModelVerdict::Refused {
        status: 200,
        body: json!({
            "errors": [{
                "message": "Entity performing the request does not have permission",
                "extensions": {
                    "userFriendlyMessage": "User does not have permission.",
                    "subCode": "PERMISSION_DENIED",
                    "code": "FORBIDDEN",
                },
            }],
            "data": null,
        }),
    }
}

/// All a commit needs, checked.
struct Ready {
    change: ModelChange,
    next: State,
    snapshot: Arc<WorkspaceSnapshot>,
    beside: Arc<Beside>,
    frames: Vec<Vec<Owned>>,
    answer: Value,
}

type Planner<'p> = &'p (dyn Fn(&Current, &ViewCaller, &mut dyn Source) -> Planned + Send + Sync);

impl StateServing {
    /// Runs what `plan` makes of the state and the caller, again in every attempt.
    pub async fn change_model(
        self: &Arc<Self>,
        asked: Asked<'_>,
        callers: &dyn Callers,
        plan: Planner<'_>,
    ) -> ModelVerdict {
        if let Err(why) = check_answer(&self.schema, asked.query, asked.operation_name) {
            return ModelVerdict::Unsupported(why.to_string());
        }
        if !callers.writes() {
            return ModelVerdict::Unsupported(
                "a change of the data model needs native identity and native writes (ECK_CRM_NATIVE_IDENTITY=on, ECK_CRM_NATIVE_WRITES=on)".into(),
            );
        }
        for attempt in 1..=MAX_ATTEMPTS {
            let held = self.writing.clone().lock_owned().await;
            let current = match self.current().await {
                Ok(current) => current,
                Err(error) => {
                    return ModelVerdict::Store(format!(
                        "the stored workspace state cannot be read: {error}"
                    ))
                }
            };
            if let Err(why) = current.fresh() {
                return ModelVerdict::Store(why);
            }
            let who = match callers.view_caller(&current).await {
                Ok(who) => who,
                Err(why) => {
                    return ModelVerdict::Unsupported(format!(
                        "changes of the data model are refused to this caller: {why}"
                    ))
                }
            };
            if !who.flags.contains(asked.right) {
                return denied();
            }
            let plan = match plan(&current, &who, &mut Made) {
                Planned::Change(plan) => *plan,
                Planned::Refused { status, body } => return ModelVerdict::Refused { status, body },
                Planned::Unsupported(why) => return ModelVerdict::Unsupported(why),
            };
            let ready = match self.ready(asked, callers, &current, plan).await {
                Ok(ready) => ready,
                Err(Stopped::Unsupported(why)) => return ModelVerdict::Unsupported(why),
                Err(Stopped::Store(why)) => return ModelVerdict::Store(why),
            };
            let ready = match ready {
                Ok(ready) => *ready,
                Err(answer) => {
                    return ModelVerdict::Done {
                        answer,
                        edited: Vec::new(),
                    }
                }
            };
            let answer = ready.answer.clone();
            let outcome = self
                .commit_model(held, &current, ready, who.workspace_id)
                .await;
            match outcome {
                Ok(written) => {
                    let edited = written.edited.iter().map(|e| (e.object, e.records));
                    return ModelVerdict::Done {
                        answer,
                        edited: edited.collect(),
                    };
                }
                Err(ModelError::Moved(why)) => {
                    info!(attempt, %why, "the stored state moved: the change of the model is planned again")
                }
                Err(ModelError::Refused(why)) => return ModelVerdict::Failed(why),
                Err(ModelError::Fault(why)) => {
                    warn!(error = %why, "the store could not write a change of the model; the state in memory is as it was");
                    return ModelVerdict::Store(why.to_string());
                }
                Err(ModelError::Unknown(why)) => {
                    warn!(%why, "the outcome of a change of the model is unknown: the state in memory is dropped and the workspace's streams are closed");
                    return ModelVerdict::Unknown(why);
                }
            }
        }
        ModelVerdict::Moved
    }

    /// `Ok(Err(answer))`: the plan changes nothing.
    async fn ready(
        &self,
        asked: Asked<'_>,
        callers: &dyn Callers,
        current: &Current,
        plan: Plan,
    ) -> Result<Result<Box<Ready>, Value>, Stopped> {
        let next = current
            .state
            .edited(&self.config, &plan.state, &mut Made)
            .map_err(unsupported)?;
        let locales = self.locales_after(current, &plan.state).await?;
        let answer = self
            .answer_after(asked, callers, current, &next, &locales, &plan.answer)
            .await?;
        if plan.state.is_empty() {
            return match plan.records.is_empty() {
                true => Ok(Err(answer)),
                false => no("records are edited and nothing of the state is"),
            };
        }
        let mut rows = StateRows::between(&current.state, &next);
        rows.locales = locales
            .iter()
            .filter(|(_, texts)| texts.0 != texts.1)
            .map(|(locale, texts)| (locale.clone(), texts.1.to_text()))
            .collect();
        let what = touched(&rows).map_err(unsupported)?;
        let id = Uuid::new_v4().to_string();
        let objects = Objects::of(&plan.state, current)?;
        let row = match what {
            Touched::Definitions => Some(objects.row_after(current, &plan.records, &id)?),
            _ if plan.records.is_empty() => None,
            _ => return no("records are edited and no definition is"),
        };
        let beside = match &row {
            Some(row) => Arc::new(Beside {
                import: current.beside.import.clone(),
                row: Some(row.clone()),
            }),
            None => current.beside.clone(),
        };
        let snapshot = match what {
            Touched::Views => current.snapshot.clone(),
            _ => self.snapshot_after(current, &next, &beside)?,
        };
        if what == Touched::Definitions {
            objects.check_records(current, &snapshot, &plan.records)?;
            self.check_indexes(&plan.records).await?;
        }
        let actor = match plan.records.is_empty() {
            true => json!({}),
            false => callers.actor(current).await.map_err(|why| {
                unsupported(format!("nobody can be named who edits the records: {why}"))
            })?,
        };
        let change = ModelChange {
            id,
            at: super::timestamp(),
            actor,
            expect: ModelExpected {
                generation: current.generation.clone(),
                revision: current.revision,
                model_revision: current.model_revision,
            },
            state: rows,
            model: row,
            tables: objects.made.into_iter().collect(),
            records: plan.records,
        };
        Ok(Ok(Box::new(Ready {
            frames: frames_of(&plan.frames, &next)?,
            change,
            next,
            snapshot,
            beside,
            answer,
        })))
    }

    /// The texts of every locale the store holds, before and after the edit; none where the edit touches no text.
    async fn locales_after(
        &self,
        current: &Current,
        edit: &StateEdit,
    ) -> Result<BTreeMap<String, (LocaleTexts, LocaleTexts)>, Stopped> {
        let mut after = BTreeMap::new();
        if edit.put_entities.is_empty() && edit.remove_entities.is_empty() {
            return Ok(after);
        }
        let stored = read_state_locales(self.store.as_ref())
            .await
            .map_err(|e| Stopped::Store(e.to_string()))?;
        for (locale, text) in stored {
            let texts = LocaleTexts::from_text(&locale, &text)
                .map_err(|e| Stopped::Store(e.to_string()))?;
            let edited = texts
                .edited(&self.config, &current.state, edit)
                .map_err(unsupported)?;
            after.insert(locale, (texts, edited));
        }
        Ok(after)
    }

    /// What the document asks of the answer, in its caller's language.
    async fn answer_after(
        &self,
        asked: Asked<'_>,
        callers: &dyn Callers,
        current: &Current,
        next: &State,
        locales: &BTreeMap<String, (LocaleTexts, LocaleTexts)>,
        answer: &Value,
    ) -> Result<Value, Stopped> {
        let withheld = rights::withheld(current, asked.query, &[], Some(callers))
            .await
            .map_err(unsupported)?;
        let held = match locales.contains_key(asked.locale) {
            true => None,
            false => self
                .texts_of(current, asked.locale)
                .await
                .map_err(unsupported)?,
        };
        let (before, after) = match locales.get(asked.locale) {
            Some((before, after)) => (Some(before), Some(after)),
            None => (held.as_deref(), held.as_deref()),
        };
        Reader::new(&self.schema, &self.config, next)
            .in_language(language(after))
            .after(&current.state, language(before))
            .withholding(withheld)
            .answer(asked.query, asked.operation_name, answer)
            .map_err(unsupported)
    }

    /// The next model, which serves whatever this one serves.
    fn snapshot_after(
        &self,
        current: &Current,
        next: &State,
        beside: &Beside,
    ) -> Result<Arc<WorkspaceSnapshot>, Stopped> {
        let snapshot = snapshot_of(&self.models, &self.schema, &self.config, next, beside)
            .map_err(|e| unsupported(format!("the model after the change is not served: {e:#}")))?;
        match lost(&current.snapshot, &snapshot) {
            Some(why) => no(format!("after the change {why}")),
            None => Ok(snapshot),
        }
    }

    /// An index of the store follows no rule.
    async fn check_indexes(&self, records: &[RecordEdit]) -> Result<(), Stopped> {
        for edit in records {
            let named = keys_of(edit);
            if named.is_empty() {
                continue;
            }
            let indexes = self
                .store
                .indexes(edit.object)
                .await
                .map_err(|e| Stopped::Store(e.to_string()))?;
            let over = indexes.iter().flat_map(|(index, _)| &index.paths);
            let mut over = over.filter_map(|path| path.first());
            if let Some(key) = over.find(|key| named.contains(key.as_str())) {
                return no(format!(
                    "a rule changes `{key}` of the object {}, which an index of the store is over",
                    edit.object
                ));
            }
        }
        Ok(())
    }

    /// The store's write, the swap and the queueing of the frames, in a task of its own that holds the lock to its end: a client that goes
    /// away leaves no committed change unannounced.
    async fn commit_model(
        self: &Arc<Self>,
        held: OwnedMutexGuard<()>,
        current: &Current,
        ready: Ready,
        workspace: String,
    ) -> Result<ModelChanged, ModelError> {
        let (this, before) = (self.clone(), current.clone());
        let of = workspace.clone();
        let task = tokio::spawn(async move {
            let _held = held;
            let written = this.store.change_model(ready.change).await;
            match &written {
                Ok(written) => {
                    let after = Current {
                        generation: before.generation.clone(),
                        revision: written.revision,
                        model_revision: written.model_revision,
                        state: Arc::new(ready.next),
                        snapshot: ready.snapshot,
                        beside: ready.beside,
                        stale: None,
                    };
                    this.swap(before.revision, &after).await;
                    if !ready.frames.is_empty() {
                        this.publish(&workspace, Frames::Model(ready.frames), before, after);
                    }
                }
                Err(ModelError::Unknown(_)) => this.forget(&workspace).await,
                Err(_) => {}
            }
            written
        });
        match task.await {
            Ok(written) => written,
            Err(error) => {
                warn!(%error, "a change of the model stopped unexpectedly");
                self.forget(&of).await;
                Err(ModelError::Unknown(
                    "the write stopped unexpectedly; see the gateway's log".into(),
                ))
            }
        }
    }
}

/// What the next model no longer says, though this one does. It is held as an `Err` and stops no building.
fn lost(now: &WorkspaceSnapshot, next: &WorkspaceSnapshot) -> Option<String> {
    let effects = |snapshot: &WorkspaceSnapshot| match &snapshot.setup {
        Ok(setup) => setup.effects.as_ref().err().cloned(),
        Err(why) => Some(why.clone()),
    };
    let ends = |now: Option<String>, next: Option<String>, what: &str| {
        let why = next.filter(|_| now.is_none())?;
        Some(format!("{what}: {why}"))
    };
    let searched = |snapshot: &WorkspaceSnapshot| {
        let found = snapshot.searched_in(crate::locale::SOURCE);
        found.is_none().then(|| "see the gateway's log".to_owned())
    };
    let roles = |snapshot: &WorkspaceSnapshot| snapshot.roles.as_ref().err().cloned();
    ends(effects(now), effects(next), "no record could be written")
        .or_else(|| ends(roles(now), roles(next), "no role could be read"))
        .or_else(|| ends(searched(now), searched(next), "nothing could be searched"))
}

/// The keys the rules of an edit touch.
fn keys_of(edit: &RecordEdit) -> BTreeSet<&str> {
    let keys = edit.rules.iter().flat_map(|rule| match rule {
        Rule::Fill { key, .. } | Rule::Drop { key } | Rule::MapValues { key, .. } => {
            vec![key.as_str()]
        }
        Rule::Move { from, to } => vec![from.as_str(), to.as_str()],
        Rule::RemoveAll => vec![],
    });
    keys.collect()
}

/// The objects a change makes and removes.
struct Objects {
    made: BTreeSet<Uuid>,
    removed: BTreeSet<Uuid>,
}

impl Objects {
    fn of(edit: &StateEdit, current: &Current) -> Result<Objects, Stopped> {
        let id = |id: &str| {
            id.parse::<Uuid>()
                .map_err(|_| unsupported(format!("the object {id} has no uuid")))
        };
        let put = edit.put_entities.iter().map(|(key, _)| key);
        let made = put
            .filter(|key| key.type_name == "Object")
            .filter(|key| current.state.entity("Object", &key.id).is_none())
            .map(|key| id(&key.id))
            .collect::<Result<BTreeSet<_>, _>>()?;
        let gone = edit.remove_entities.iter();
        let removed = gone
            .filter(|key| key.type_name == "Object")
            .map(|key| id(&key.id))
            .collect::<Result<BTreeSet<_>, _>>()?;
        let row = current.beside.row.as_ref();
        let known = |id: &Uuid| {
            current
                .beside
                .import
                .as_ref()
                .is_some_and(|mark| mark.object(*id).is_some())
                || row.is_some_and(|row| row.removed.contains(id))
        };
        match made.iter().find(|id| known(id)) {
            Some(id) => no(format!("the id of the new object {id} was used before")),
            None => Ok(Objects { made, removed }),
        }
    }

    /// The row beside the model after the change (3.5).
    fn row_after(
        &self,
        current: &Current,
        records: &[RecordEdit],
        change: &str,
    ) -> Result<ModelRow, Stopped> {
        let beside = &current.beside;
        let mut row = beside.row.clone().unwrap_or_default();
        row.change = Some(change.to_owned());
        for edit in records.iter().filter(|e| !self.removed.contains(&e.object)) {
            let withheld = beside.withheld(edit.object);
            let left = withheld_after(edit, withheld.clone())?;
            if left != withheld {
                row.withheld.insert(edit.object, left);
            }
        }
        row.made.extend(&self.made);
        for id in &self.removed {
            row.withheld.remove(id);
            let mark = beside.import.as_ref();
            if !row.made.remove(id) && mark.is_some_and(|mark| mark.object(*id).is_some()) {
                row.removed.insert(*id);
            }
        }
        Ok(row)
    }

    /// Checks 1 and 7: whose records may be edited, and that they follow the definitions.
    fn check_records(
        &self,
        current: &Current,
        next: &WorkspaceSnapshot,
        records: &[RecordEdit],
    ) -> Result<(), Stopped> {
        let mut edits: BTreeMap<Uuid, &RecordEdit> = BTreeMap::new();
        for edit in records {
            let object = edit.object;
            if edits.insert(object, edit).is_some() {
                return no(format!("the records of {object} are edited twice"));
            }
            let removes = edit.rules.contains(&Rule::RemoveAll);
            if removes != self.removed.contains(&object) {
                return no(match removes {
                    true => format!("the records of {object} are removed, and the object stays"),
                    false => format!("the records of {object} are edited, and the object goes"),
                });
            }
            if !removes && !current.beside.holds(object) {
                return no(format!("the records of {object} were not imported"));
            }
            if !removes && current.beside.is_viewer_scoped(object) {
                return no(format!(
                    "of {object} the store holds the records of one viewer only"
                ));
            }
        }
        if let Some(id) = self.removed.iter().find(|id| !edits.contains_key(*id)) {
            return no(format!("the object {id} goes, and its records stay"));
        }
        let before = &current.snapshot.workspace;
        for object in before.objects() {
            let Some(after) = next.workspace.object_by_id(object.id) else {
                continue;
            };
            if current.beside.holds(object.id) || current.beside.is_viewer_scoped(object.id) {
                let edit = edits.get(&object.id).copied();
                records_follow(object, after, edit).map_err(unsupported)?;
            }
        }
        Ok(())
    }
}

/// The withheld keys of an object behind its rules. A rule or a condition that has to know a value the import withheld is refused.
fn withheld_after(
    edit: &RecordEdit,
    mut withheld: BTreeSet<String>,
) -> Result<BTreeSet<String>, Stopped> {
    let object = edit.object;
    let unknown = |key: &str| {
        no(format!(
            "`{key}` of the object {object} was withheld from the import of some records: its values are not known"
        ))
    };
    for rule in &edit.rules {
        match rule {
            Rule::Fill { key, .. } | Rule::MapValues { key, .. } if withheld.contains(key) => {
                return unknown(key)
            }
            Rule::Move { to, .. } if withheld.contains(to) => return unknown(to),
            Rule::Move { from, to } => {
                if withheld.remove(from) {
                    withheld.insert(to.clone());
                }
            }
            Rule::Drop { key } => {
                withheld.remove(key);
            }
            Rule::Fill { .. } | Rule::MapValues { .. } | Rule::RemoveAll => {}
        }
    }
    let paths = edit.conditions.iter().flat_map(|c| c.paths());
    for key in paths.filter_map(|path| path.first()) {
        if withheld.contains(key) {
            return unknown(key);
        }
    }
    Ok(withheld)
}

/// The events as a stream is sent them, each with the token its collection has after the change.
fn frames_of(frames: &[Vec<ModelEvent>], next: &State) -> Result<Vec<Vec<Owned>>, Stopped> {
    let of = |event: &ModelEvent| -> Result<Owned, Stopped> {
        let mut hashes = next.hashes.iter();
        let hash = hashes.find(|(collection, _)| *collection == event.collection);
        let (_, hash) = hash.ok_or_else(|| {
            unsupported(format!(
                "an event of {} is told, and that collection has no hash",
                event.collection
            ))
        })?;
        Ok(shown(event, hash))
    };
    frames
        .iter()
        .filter(|frame| !frame.is_empty())
        .map(|frame| frame.iter().map(of).collect())
        .collect()
}

fn shown(event: &ModelEvent, hash: &str) -> Owned {
    let (before, after) = (event.before.as_ref(), event.after.as_ref());
    let side = |row: Option<&Value>, field: &str| {
        let value = row.and_then(|row| row.get(field));
        value.cloned().unwrap_or(Value::Null)
    };
    let diff = event.updated_fields.as_ref().map(|fields| {
        let of = |field: &String| {
            let sides = json!({ "before": side(before, field), "after": side(after, field) });
            (field.clone(), sides)
        };
        fields.iter().map(of).collect::<Map<_, _>>()
    });
    let owner = (event.collection == "navigationMenuItem")
        .then(|| side(after.or(before), "userWorkspaceId"))
        .and_then(|owner| owner.as_str().map(str::to_owned));
    Owned {
        owner,
        shown: json!({
            "type": match event.kind {
                ModelEventKind::Created => "CREATED",
                ModelEventKind::Updated => "UPDATED",
                ModelEventKind::Deleted => "DELETED",
            },
            "metadataName": event.collection,
            "recordId": event.id,
            "updatedCollectionHash": hash,
            "properties": {
                "updatedFields": event.updated_fields,
                "before": event.before,
                "after": event.after,
                "diff": diff,
            },
        }),
    }
}

impl ModelVerdict {
    /// The answer to a change that is refused by name; `None`: the caller has it, or the reference's words for it.
    pub fn told(&self) -> Option<Value> {
        Some(match self {
            ModelVerdict::Done { .. } | ModelVerdict::Refused { .. } => return None,
            ModelVerdict::Failed(why @ ModelRefusal::TooLarge { .. }) => {
                crate::native::refusal(&why.to_string())
            }
            ModelVerdict::Failed(_) => return None,
            ModelVerdict::Unsupported(why) => crate::native::refusal(why),
            ModelVerdict::Moved => Unsettled::Moved.refusal(),
            ModelVerdict::Store(why) => not_written(why),
            ModelVerdict::Unknown(why) => perhaps_written(why),
        })
    }
}
