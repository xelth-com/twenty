//! The rows of an edited state (WP-087, 2.4): one function writes them, with the mark and the log of the state, inside the transaction it
//! is given. A view write, a change of the model and a change of who may do what each bring their own [`StateRows`].

use std::collections::{HashMap, HashSet};

use surrealdb::engine::local::Db;
use surrealdb::types::{Object, RecordId, Value};

use super::model_write::RecordsWritten;
use super::{
    as_u64, classify_state_errors, db_error, get_string, into_rows, valid_instant, CommitFault,
    StandaloneStore,
};
use crate::model::{raises_model, ModelChange, ModelError, ModelRow, StateRows};
use crate::{StateMark, StateWriteError, StoreError};

/// One write of the state: what it was made against, and what it leaves.
pub(super) struct StateStep<'a> {
    /// Written into the mark and into every event.
    pub id: &'a str,
    pub at: &'a str,
    pub generation: &'a str,
    pub revision: u64,
    /// Compared where the step was made from the model.
    pub model_revision: Option<u64>,
    pub rows: &'a StateRows,
    /// The row beside the model; `None`: it stays.
    pub model: Option<&'a ModelRow>,
}

#[derive(Debug, Clone, Copy)]
pub(super) struct StepWritten {
    pub revision: u64,
    pub model_revision: u64,
    pub first_seq: u64,
    pub last_seq: u64,
}

type Pair = (String, String);

/// What the store holds of the rows a step names.
struct Before {
    mark: StateMark,
    seq: u64,
    view_rows: HashMap<Pair, (u64, String)>,
    entities: HashMap<Pair, String>,
    roots: HashMap<Pair, String>,
    control: Option<String>,
    model: Option<String>,
}

fn view_row_id(kind: &str, id: &str) -> RecordId {
    RecordId::new("crm_state_view_row", format!("{kind}/{id}"))
}

fn entity_id(type_name: &str, id: &str) -> RecordId {
    RecordId::new("crm_state_entity", format!("{type_name}/{id}"))
}

fn root_id(field: &str, args: &str) -> RecordId {
    RecordId::new("crm_state_root", format!("{field}/{args}"))
}

/// The events of one write in the log of the state. The only place that makes them.
pub(super) struct Journal {
    batch: String,
    at: String,
    first: u64,
    last: u64,
    rows: Vec<Value>,
}

impl Journal {
    /// `after`: the sequence number of the last event stored.
    pub fn new(batch: String, at: String, after: u64) -> Journal {
        Journal {
            batch,
            at,
            first: after + 1,
            last: after,
            rows: Vec::new(),
        }
    }

    pub fn entity(&mut self, key: (&str, &str), before: Option<&str>, after: Option<&str>) {
        let redacted = |text: &str| redact(Some(key.0), text);
        self.push(
            "entity",
            format!("{}/{}", key.0, key.1),
            before.map(redacted),
            after.map(redacted),
        );
    }

    pub fn root(&mut self, key: (&str, &str), before: Option<&str>, after: Option<&str>) {
        let redacted = |text: &str| redact(None, text);
        self.push(
            "root",
            format!("{}({})", key.0, key.1),
            before.map(redacted),
            after.map(redacted),
        );
    }

    pub fn view_row(&mut self, name: String, before: Option<String>, after: Option<String>) {
        self.push("view_row", name, before, after);
    }

    pub fn control(&mut self, before: Option<String>, after: String) {
        self.push("control", "control".into(), before, Some(after));
    }

    pub fn model(&mut self, before: Option<String>, after: Option<String>) {
        self.push("control", "model".into(), before, after);
    }

    fn push(&mut self, what: &str, name: String, before: Option<String>, after: Option<String>) {
        let kind = match (&before, &after) {
            (None, _) => "created",
            (Some(_), Some(_)) => "updated",
            (Some(_), None) => "destroyed",
        };
        self.last += 1;
        let mut row = Object::new();
        row.insert(
            "id",
            Value::RecordId(RecordId::new(
                "crm_state_event",
                format!("{:020}", self.last),
            )),
        );
        row.insert("seq", self.last as i64);
        row.insert("batch", self.batch.clone());
        row.insert("kind", kind);
        row.insert("what", what);
        row.insert("name", name);
        row.insert("before", before.map_or(Value::Null, Value::String));
        row.insert("after", after.map_or(Value::Null, Value::String));
        row.insert("at", self.at.clone());
        self.rows.push(Value::Object(row));
    }

    /// (first, last) sequence number written, and the rows.
    pub fn done(self) -> (u64, u64, Vec<Value>) {
        (self.first, self.last, self.rows)
    }
}

/// What the log shows as `"***"`; the rows themselves hold the value.
const SECRETS: [(&str, &str); 2] = [("Webhook", "secret"), ("Workspace", "inviteHash")];

/// The text of an entity of a type, or of a root, as the log may show it. Of what lies inside a text the type is not told, so there the
/// name of the key decides.
fn redact(type_name: Option<&str>, text: &str) -> String {
    // a key can be written with escapes, though our own serialiser does it to no letter
    if !text.contains("\\u") && !SECRETS.iter().any(|(_, field)| text.contains(field)) {
        return text.to_owned();
    }
    let Ok(mut value) = serde_json::from_str::<serde_json::Value>(text) else {
        return "\"***\"".to_owned();
    };
    if hide(type_name, &mut value) {
        value.to_string()
    } else {
        text.to_owned()
    }
}

fn hide(type_name: Option<&str>, value: &mut serde_json::Value) -> bool {
    let mut hidden = false;
    match value {
        serde_json::Value::Object(map) => {
            for (key, held) in map.iter_mut() {
                let secret = SECRETS
                    .iter()
                    .any(|(t, field)| field == key && type_name.is_none_or(|n| n == *t));
                if secret && !held.is_null() {
                    *held = "***".into();
                    hidden = true;
                } else {
                    hidden |= hide(None, held);
                }
            }
        }
        serde_json::Value::Array(items) => {
            for item in items {
                hidden |= hide(None, item);
            }
        }
        _ => {}
    }
    hidden
}

/// What can be said of a step without the database.
pub(super) fn check_step(step: &StateStep<'_>) -> Result<(), StoreError> {
    const KINDS: [&str; 7] = [
        "view",
        "viewField",
        "viewFilter",
        "viewFilterGroup",
        "viewSort",
        "viewGroup",
        "navigationMenuItem",
    ];
    let bad = |what: String| Err(StoreError::Invalid(what));
    let rows = step.rows;
    if step.id.is_empty() || step.id.len() > 128 {
        return bad("a state change needs an id of 1 to 128 characters".into());
    }
    if rows.control.revision != step.revision.saturating_add(1) {
        return bad(format!(
            "the change makes revision {} against revision {}: it must be one more",
            rows.control.revision, step.revision
        ));
    }
    if !valid_instant(step.at) {
        return bad(format!("`at` is not an instant: {:?}", step.at));
    }
    let mut seen: HashSet<(&str, &str)> = HashSet::new();
    for r in &rows.put_rows {
        if !KINDS.contains(&r.kind.as_str()) || r.id.is_empty() {
            return bad(format!("not a view row: {}/{}", r.kind, r.id));
        }
        if !seen.insert((&r.kind, &r.id)) {
            return bad(format!("the view row {}/{} is put twice", r.kind, r.id));
        }
    }
    for (kind, id) in &rows.remove_rows {
        if !KINDS.contains(&kind.as_str()) || id.is_empty() {
            return bad(format!("not a view row: {kind}/{id}"));
        }
        if !seen.insert((kind, id)) {
            return bad(format!("the view row {kind}/{id} is named twice"));
        }
    }
    raises_model(rows)?;
    let mut seen: HashSet<(&str, &str)> = HashSet::new();
    let put = rows.put_entities.iter().map(|(t, id, _)| (t, id));
    for (t, id) in put.chain(rows.remove_entities.iter().map(|(t, id)| (t, id))) {
        if id.is_empty() {
            return bad(format!("an entity {t} without an id"));
        }
        if !seen.insert((t, id)) {
            return bad(format!("the entity {t}/{id} is named twice"));
        }
    }
    let mut seen: HashSet<(&str, &str)> = HashSet::new();
    let put = rows.put_roots.iter().map(|(f, a, _)| (f, a));
    for (field, args) in put.chain(rows.remove_roots.iter().map(|(f, a)| (f, a))) {
        if !seen.insert((field, args)) {
            return bad(format!("the root {field}({args}) is named twice"));
        }
    }
    Ok(())
}

impl StandaloneStore {
    /// A step in a transaction of its own, checked before ([`check_step`]), with what a change of the model does to records and tables.
    pub(super) async fn write_step(
        &self,
        step: &StateStep<'_>,
        change: Option<&ModelChange>,
    ) -> Result<(StepWritten, RecordsWritten), ModelError> {
        // One at a time with `apply`, `replace_state` and the other writes: the state events have a sequence of their own,
        // read and written inside the transaction.
        let _serial = self.apply_lock.lock().await;
        let tx = self
            .db
            .clone()
            .begin()
            .await
            .map_err(|e| ModelError::Fault(db_error(e)))?;
        let injected = self
            .commit_fault
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take();
        let made = match self.step_in(&tx, step).await {
            Ok(written) => match change {
                Some(change) => self
                    .edit_records(&tx, change, &written)
                    .await
                    .map(|records| (written, records)),
                None => Ok((written, RecordsWritten::default())),
            },
            Err(e) => Err(e.into()),
        };
        match made {
            Ok((written, records)) => {
                if let Err(e) = self.commit_state(tx, injected).await {
                    // whatever the commit's error - a conflict included: it is only what the commit said - the mark decides
                    let said = classify_state_errors(vec![(0, e)], true);
                    if let Err(e) = self.reconcile(step, &said, injected).await {
                        if matches!(e, StateWriteError::Unknown(_)) {
                            self.forget(&records.removed);
                        }
                        return Err(e.into());
                    }
                }
                self.forget(&records.removed);
                self.remember(records.defined.iter().cloned());
                Ok((written, records))
            }
            Err(e) => {
                if let Err(c) = tx.cancel().await {
                    tracing::warn!("cancelling an abandoned state transaction failed: {c}");
                }
                Err(e)
            }
        }
    }

    /// After ANY error of the commit (`why`, a conflict included: a retry is safe only after a confirmed abort, and "the commit
    /// said conflict" is only what the commit said): the mark is read again. It holds the change's id - the change landed; it is
    /// as the change expected it - nothing landed: `Moved` if the commit said conflict, the fault otherwise; it moved otherwise - `Moved`; it cannot be read - the outcome is `Unknown`.
    async fn reconcile(
        &self,
        step: &StateStep<'_>,
        why: &StateWriteError,
        fault: Option<CommitFault>,
    ) -> Result<(), StateWriteError> {
        let reread = if fault == Some(CommitFault::AfterCommitRereadFails) {
            Err(StoreError::Unavailable(
                "injected: the mark cannot be read".into(),
            ))
        } else {
            crate::state::read_state_mark(self).await
        };
        match reread {
            Ok(Some(mark)) if mark.change.as_deref() == Some(step.id) => {
                tracing::warn!(change = %step.id, %why, "the commit of a state change reported an error, and the change landed");
                Ok(())
            }
            Ok(Some(mark))
                if mark.generation == step.generation && mark.revision == step.revision =>
            {
                Err(match why {
                    StateWriteError::Fault(e) => StateWriteError::Fault(StoreError::Unavailable(
                        format!("the commit failed and nothing landed (the mark is as it was): {e}"),
                    )),
                    other => other.clone(),
                })
            }
            Ok(Some(mark)) => Err(StateWriteError::Moved(format!(
                "the commit reported {why}, and the mark is at generation {} revision {} with another change",
                mark.generation, mark.revision
            ))),
            Ok(None) => Err(StateWriteError::Unknown(format!(
                "the commit reported {why}, and the store holds no state mark any more"
            ))),
            Err(e) => Err(StateWriteError::Unknown(format!(
                "the commit reported {why}, and the mark cannot be read again: {e}"
            ))),
        }
    }

    /// Writes a step inside a transaction it does not end: reads the mark and what the events need, compares, writes everything in one
    /// query and reads every statement's error.
    async fn step_in(
        &self,
        tx: &surrealdb::method::Transaction<Db>,
        step: &StateStep<'_>,
    ) -> Result<StepWritten, StateWriteError> {
        let fault = StateWriteError::Fault;
        let rows = step.rows;
        let raises = raises_model(rows).map_err(fault)?;
        let before = self.before(tx, rows).await?;
        let mark = &before.mark;
        if mark.format != crm_state::viewstate::STATE_FORMAT {
            return Err(fault(StoreError::Unavailable(format!(
                "the stored state is of format {}, this store writes format {}",
                mark.format,
                crm_state::viewstate::STATE_FORMAT
            ))));
        }
        // The generation and the revision together: the revision restarts with every import.
        if mark.generation != step.generation || mark.revision != step.revision {
            return Err(StateWriteError::Moved(format!(
                "the change was made against generation {} revision {}, the store holds generation {} revision {}",
                step.generation, step.revision, mark.generation, mark.revision
            )));
        }
        if step
            .model_revision
            .is_some_and(|expected| expected != mark.model_revision)
        {
            return Err(StateWriteError::Moved(format!(
                "the change was made against another model than that of revision {}",
                mark.model_revision
            )));
        }
        if let Some(s) = &mark.stale {
            return Err(fault(StoreError::Unavailable(format!(
                "the stored workspace state is marked stale since {}: it is not written to",
                s.at
            ))));
        }
        if let Some((locale, _)) = rows.locales.iter().find(|(l, _)| !mark.locales.contains(l)) {
            return Err(fault(StoreError::Invalid(format!(
                "the store holds no texts of the locale {locale}"
            ))));
        }

        let not_stored = |what: String| {
            StateWriteError::Fault(StoreError::Invalid(format!(
                "the {what} to remove is not stored"
            )))
        };
        let mut journal = Journal::new(step.id.to_owned(), step.at.to_owned(), before.seq);
        let mut gone: Vec<Value> = Vec::new();
        let joined = |ord: u64, text: &str| format!("{ord}\n{text}");
        let mut view_rows: Vec<Value> = Vec::new();
        for r in &rows.put_rows {
            let old = before.view_rows.get(&(r.kind.clone(), r.id.clone()));
            let record = Value::RecordId(view_row_id(&r.kind, &r.id));
            gone.push(record.clone());
            let mut row = Object::new();
            row.insert("id", record);
            row.insert("kind", r.kind.clone());
            row.insert("row_id", r.id.clone());
            row.insert("ord", r.ord as i64);
            row.insert("text", r.text.clone());
            view_rows.push(Value::Object(row));
            journal.view_row(
                format!("{}/{}", r.kind, r.id),
                old.map(|(o, t)| joined(*o, t)),
                Some(joined(r.ord, &r.text)),
            );
        }
        for (kind, id) in &rows.remove_rows {
            let (ord, text) = before
                .view_rows
                .get(&(kind.clone(), id.clone()))
                .ok_or_else(|| not_stored(format!("view row {kind}/{id}")))?;
            gone.push(Value::RecordId(view_row_id(kind, id)));
            journal.view_row(format!("{kind}/{id}"), Some(joined(*ord, text)), None);
        }

        let mut entities = mark.entities;
        let mut entity_rows: Vec<Value> = Vec::new();
        for (t, id, doc) in &rows.put_entities {
            let old = before.entities.get(&(t.clone(), id.clone()));
            if old == Some(doc) {
                continue;
            }
            let record = Value::RecordId(entity_id(t, id));
            match old {
                Some(_) => gone.push(record.clone()),
                None => entities += 1,
            }
            entity_rows.push(row_of(
                record,
                [("type_name", t), ("entity_id", id), ("doc", doc)],
            ));
            journal.entity((t, id), old.map(String::as_str), Some(doc));
        }
        for (t, id) in &rows.remove_entities {
            let old = before
                .entities
                .get(&(t.clone(), id.clone()))
                .ok_or_else(|| not_stored(format!("entity {t}/{id}")))?;
            entities = entities.saturating_sub(1);
            gone.push(Value::RecordId(entity_id(t, id)));
            journal.entity((t, id), Some(old), None);
        }

        let mut roots = mark.roots;
        let mut root_rows: Vec<Value> = Vec::new();
        for (field, args, top) in &rows.put_roots {
            let old = before.roots.get(&(field.clone(), args.clone()));
            if old == Some(top) {
                continue;
            }
            let record = Value::RecordId(root_id(field, args));
            match old {
                Some(_) => gone.push(record.clone()),
                None => roots += 1,
            }
            root_rows.push(row_of(
                record,
                [("field", field), ("args", args), ("top", top)],
            ));
            journal.root((field, args), old.map(String::as_str), Some(top));
        }
        for (field, args) in &rows.remove_roots {
            let old = before
                .roots
                .get(&(field.clone(), args.clone()))
                .ok_or_else(|| not_stored(format!("root {field}({args})")))?;
            roots = roots.saturating_sub(1);
            gone.push(Value::RecordId(root_id(field, args)));
            journal.root((field, args), Some(old), None);
        }

        let control = crate::state::control_text(&rows.hashes, &rows.control);
        journal.control(before.control, control.clone());
        let model_row = step.model.map(ModelRow::to_text);
        if let Some(text) = &model_row {
            journal.model(before.model, Some(text.clone()));
        }
        let (first_seq, last_seq, events) = journal.done();
        let model_revision = if raises {
            rows.control.revision
        } else {
            mark.model_revision
        };

        let mut statements: Vec<&str> = Vec::new();
        let mut vars = Object::new();
        if !gone.is_empty() {
            statements.push("DELETE $gone RETURN NONE");
            vars.insert("gone", Value::Array(gone.into()));
        }
        for (name, statement, inserted) in [
            (
                "view_rows",
                "INSERT INTO crm_state_view_row $view_rows RETURN NONE",
                view_rows,
            ),
            (
                "entity_rows",
                "INSERT INTO crm_state_entity $entity_rows RETURN NONE",
                entity_rows,
            ),
            (
                "root_rows",
                "INSERT INTO crm_state_root $root_rows RETURN NONE",
                root_rows,
            ),
        ] {
            if !inserted.is_empty() {
                statements.push(statement);
                vars.insert(name, Value::Array(inserted.into()));
            }
        }
        if !rows.locales.is_empty() {
            statements.push("FOR $l IN $locales { UPDATE $l.id SET text = $l.text RETURN NONE; }");
            let texts: Vec<Value> = rows
                .locales
                .iter()
                .map(|(locale, text)| {
                    let record = RecordId::new("crm_state_locale", locale.clone());
                    row_of(Value::RecordId(record), [("text", text)])
                })
                .collect();
            vars.insert("locales", Value::Array(texts.into()));
        }
        statements.push("UPSERT crm_state_control:current SET text = $control RETURN NONE");
        vars.insert("control", control);
        if let Some(text) = model_row {
            statements.push("UPSERT crm_state_control:model SET text = $model RETURN NONE");
            vars.insert("model", text);
        }
        statements.push("INSERT INTO crm_state_event $events RETURN NONE");
        vars.insert("events", Value::Array(events.into()));
        statements.push("UPSERT crm_state_seq:current SET seq = $seq RETURN NONE");
        vars.insert("seq", last_seq as i64);
        statements.push(
            "UPDATE crm_state_mark:current SET data.revision = $revision, data.model_revision = $model_revision, \
             data.view_rows = $count, data.entities = $entities, data.roots = $roots, data.change = $change RETURN NONE",
        );
        vars.insert("change", step.id.to_owned());
        vars.insert("revision", rows.control.revision as i64);
        vars.insert("model_revision", model_revision as i64);
        vars.insert("count", rows.view_rows as i64);
        vars.insert("entities", entities as i64);
        vars.insert("roots", roots as i64);
        let writes = tx.query(statements.join(";\n")).bind(Value::Object(vars));
        let mut written = self.run(writes).await.map_err(fault)?;
        let errors = written.take_errors();
        if !errors.is_empty() {
            return Err(classify_state_errors(errors.into_iter().collect(), false));
        }
        Ok(StepWritten {
            revision: rows.control.revision,
            model_revision,
            first_seq,
            last_seq,
        })
    }

    async fn before(
        &self,
        tx: &surrealdb::method::Transaction<Db>,
        rows: &StateRows,
    ) -> Result<Before, StateWriteError> {
        let ids = |list: Vec<RecordId>| {
            Value::Array(
                list.into_iter()
                    .map(Value::RecordId)
                    .collect::<Vec<_>>()
                    .into(),
            )
        };
        let put = rows.put_rows.iter().map(|r| view_row_id(&r.kind, &r.id));
        let removed = rows.remove_rows.iter().map(|(k, id)| view_row_id(k, id));
        let mut vars = Object::new();
        vars.insert("rows", ids(put.chain(removed).collect()));
        let put = rows.put_entities.iter().map(|(t, id, _)| entity_id(t, id));
        let removed = rows.remove_entities.iter().map(|(t, id)| entity_id(t, id));
        vars.insert("entities", ids(put.chain(removed).collect()));
        let put = rows.put_roots.iter().map(|(f, a, _)| root_id(f, a));
        let removed = rows.remove_roots.iter().map(|(f, a)| root_id(f, a));
        vars.insert("roots", ids(put.chain(removed).collect()));
        let read = tx
            .query(
                "SELECT VALUE data FROM crm_state_mark:current;\n\
                 SELECT VALUE seq FROM crm_state_seq:current;\n\
                 SELECT kind, row_id, ord, text FROM $rows;\n\
                 SELECT type_name, entity_id, doc FROM $entities;\n\
                 SELECT field, args, top FROM $roots;\n\
                 SELECT VALUE text FROM crm_state_control:current;\n\
                 SELECT VALUE text FROM crm_state_control:model",
            )
            .bind(Value::Object(vars));
        let mut read = self.run(read).await.map_err(StateWriteError::Fault)?;
        let errors = read.take_errors();
        if !errors.is_empty() {
            return Err(classify_state_errors(errors.into_iter().collect(), false));
        }
        before_of(&mut read).map_err(StateWriteError::Fault)
    }
}

fn row_of<const N: usize>(id: Value, texts: [(&str, &String); N]) -> Value {
    let mut row = Object::new();
    row.insert("id", id);
    for (name, text) in texts {
        row.insert(name, text.clone());
    }
    Value::Object(row)
}

fn before_of(read: &mut surrealdb::IndexedResults) -> Result<Before, StoreError> {
    let mut take = |index: usize| into_rows(read.take::<Value>(index).map_err(db_error)?);
    let mark = mark_in(take(0)?)?.ok_or_else(|| {
        StoreError::Unavailable("the store holds no workspace state (no state mark)".into())
    })?;
    let seq = take(1)?
        .into_iter()
        .next()
        .map(|v| as_u64(&v, "crm_state_seq.seq"))
        .transpose()?
        .unwrap_or(0);
    let mut view_rows = HashMap::new();
    for row in take(2)? {
        let row = object_of(row)?;
        let ord = row
            .get("ord")
            .ok_or_else(|| StoreError::Unavailable("a state view row has no `ord`".into()))?;
        view_rows.insert(
            (get_string(&row, "kind")?, get_string(&row, "row_id")?),
            (
                as_u64(ord, "crm_state_view_row.ord")?,
                get_string(&row, "text")?,
            ),
        );
    }
    let mut texts = |index: usize, names: [&str; 3]| -> Result<HashMap<Pair, String>, StoreError> {
        let mut out = HashMap::new();
        for row in take(index)? {
            let row = object_of(row)?;
            out.insert(
                (get_string(&row, names[0])?, get_string(&row, names[1])?),
                get_string(&row, names[2])?,
            );
        }
        Ok(out)
    };
    let entities = texts(3, ["type_name", "entity_id", "doc"])?;
    let roots = texts(4, ["field", "args", "top"])?;
    let mut control = |index: usize| match take(index)?.into_iter().next() {
        Some(Value::String(text)) => Ok(Some(text)),
        Some(_) => Err(StoreError::Unavailable(
            "a control text of the state is not text".into(),
        )),
        None => Ok(None),
    };
    let (control, model) = (control(5)?, control(6)?);
    Ok(Before {
        mark,
        seq,
        view_rows,
        entities,
        roots,
        control,
        model,
    })
}

fn object_of(row: Value) -> Result<Object, StoreError> {
    match row {
        Value::Object(row) => Ok(row),
        _ => Err(StoreError::Unavailable(
            "a state row is not an object".into(),
        )),
    }
}

/// The mark in the result of `SELECT VALUE data FROM crm_state_mark:current`.
pub(super) fn mark_in(rows: Vec<Value>) -> Result<Option<StateMark>, StoreError> {
    let Some(row) = rows.into_iter().next() else {
        return Ok(None);
    };
    let serde_json::Value::Object(map) = row.into_json_value() else {
        return Err(StoreError::Unavailable(
            "the state mark is not an object".into(),
        ));
    };
    StateMark::from_data(&map)
        .map(Some)
        .map_err(StoreError::Unavailable)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_log_shows_no_secret() {
        let webhook = r#"{"id":"w","secret":"s3","description":null}"#;
        assert_eq!(
            redact(Some("Webhook"), webhook),
            r#"{"id":"w","secret":"***","description":null}"#
        );
        let none = r#"{"id":"w", "secret":null}"#;
        assert_eq!(redact(Some("Webhook"), none), none, "as it was written");
        // another type's key of the same name is no secret; in a root, or inside another entity, the name decides
        let other = r#"{"id":"o","inviteHash":"h"}"#;
        assert_eq!(redact(Some("Object"), other), other);
        assert_eq!(
            redact(None, r#"[{"id":"w","secret":"s3"}]"#),
            r#"[{"id":"w","secret":"***"}]"#
        );
        assert_eq!(
            redact(Some("Object"), r#"{"workspace":{"inviteHash":"h"}}"#),
            r#"{"workspace":{"inviteHash":"***"}}"#
        );
        assert_eq!(redact(None, "secret, not JSON"), "\"***\"");
        assert_eq!(
            redact(Some("Webhook"), r#"{"id":"w","s\u0065cret":"s3"}"#),
            r#"{"id":"w","secret":"***"}"#
        );
    }

    #[test]
    fn the_kind_of_an_event_follows_from_what_it_shows() {
        let mut journal = Journal::new("b".into(), "at".into(), 7);
        journal.entity(("Webhook", "w"), None, Some(r#"{"secret":"s"}"#));
        journal.entity(("Webhook", "w"), Some(r#"{"secret":"s"}"#), Some("{}"));
        journal.root(("webhooks", "{}"), Some("[]"), None);
        let (first, last, rows) = journal.done();
        assert_eq!((first, last), (8, 10));
        let text = |row: &Value, name: &str| match row {
            Value::Object(row) => get_string(row, name).unwrap(),
            _ => panic!("not an object"),
        };
        let kinds: Vec<String> = rows.iter().map(|r| text(r, "kind")).collect();
        assert_eq!(kinds, ["created", "updated", "destroyed"]);
        assert_eq!(text(&rows[0], "after"), r#"{"secret":"***"}"#);
        assert_eq!(text(&rows[1], "before"), r#"{"secret":"***"}"#);
        assert_eq!(text(&rows[2], "name"), "webhooks({})");
    }
}
