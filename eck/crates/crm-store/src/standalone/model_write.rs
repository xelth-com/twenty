//! What a change of the data model does to records and tables (WP-087, 3.2, 3.3), inside the transaction of its state rows. Every
//! document is made by [`apply_rules`], the one function a reader of the log uses too; the database only passes over the records no rule
//! can touch.

use std::collections::{BTreeMap, BTreeSet};
use std::ops::Bound;

use crm_core::model_edit::{
    apply_rules, Applied, Budget, Condition, ModelRefusal, RecordEdit, Rule, RULES_VERSION,
};
use surrealdb::engine::local::Db;
use surrealdb::method::Transaction;
use surrealdb::types::{Object, RecordId, RecordIdKey, RecordIdKeyRange, SurrealValue, Value};
use uuid::Uuid;

use super::state_write::StepWritten;
use super::{
    as_u64, classify_state_errors, db_error, event_id, get_string, into_rows, StandaloneStore,
    StoredModelEdit,
};
use crate::key::table_of;
use crate::model::{EditedObject, ModelChange, ModelError};
use crate::schema::OBJECT_TABLES;
use crate::{Data, StoreError};

/// Records read and written at a time.
const PAGE: usize = 500;

/// How many records a refusal names.
const NAMED: usize = 100;

/// What of a change is not in the log of the state.
#[derive(Debug, Default)]
pub(super) struct RecordsWritten {
    pub edited: Vec<EditedObject>,
    /// Tables that are there once the change is committed, and those that are not.
    pub defined: Vec<String>,
    pub removed: Vec<String>,
}

struct Row {
    id: String,
    uuid: Uuid,
    workspace: String,
    rev: u64,
    data: Data,
}

/// The records of one object edited or removed.
#[derive(Default)]
struct Done {
    records: u64,
    workspace: String,
}

fn invalid(what: String) -> ModelError {
    ModelError::Fault(StoreError::Invalid(what))
}

fn damaged(what: String) -> ModelError {
    ModelError::Fault(StoreError::Unavailable(what))
}

/// What can be said of the records' part of a change without the database.
pub(super) fn check_records(change: &ModelChange) -> Result<(), ModelError> {
    let mut seen: Vec<Uuid> = Vec::new();
    let edited = change.records.iter().map(|edit| &edit.object);
    for object in edited.chain(&change.tables) {
        if seen.contains(object) {
            return Err(invalid(format!(
                "the object {object} is made or edited twice in one change"
            )));
        }
        seen.push(*object);
    }
    change
        .records
        .iter()
        .try_for_each(|edit| edit.check().map_err(invalid))
}

/// Which records a rule may change: all it does change, and maybe more. A rule sees the outcome of the rules before it, and a record none of
/// their conditions names is still the stored one there.
fn may_change(rules: &[Rule]) -> String {
    let named = |rule: &Rule| match rule {
        Rule::Fill { key, .. } => empty(key),
        Rule::Drop { key } | Rule::MapValues { key, .. } | Rule::Move { from: key, .. } => {
            format!("(data.{key} != NONE AND data.{key} != NULL)")
        }
        Rule::RemoveAll => "true".to_owned(),
    };
    match rules {
        [] => "false".to_owned(),
        rules => rules.iter().map(named).collect::<Vec<_>>().join(" OR "),
    }
}

/// Where a key can be empty: an object with parts is one when all its parts are, which [`apply_rules`] tells.
fn empty(key: &str) -> String {
    format!("(data.{key} = NONE OR data.{key} = NULL OR type::is_object(data.{key}))")
}

/// A value as it is compared: 1 and 1.0 are one number.
fn compared(value: &serde_json::Value) -> String {
    match value.as_f64() {
        Some(number) => format!("{number:?}"),
        None => value.to_string(),
    }
}

impl StandaloneStore {
    /// Defines the tables, edits the records, asks the conditions and writes one event per edited object.
    pub(super) async fn edit_records(
        &self,
        tx: &Transaction<Db>,
        change: &ModelChange,
        written: &StepWritten,
    ) -> Result<RecordsWritten, ModelError> {
        let mut out = RecordsWritten::default();
        let objects = change.records.iter().map(|edit| edit.object);
        let tables = objects.chain(change.tables.iter().copied()).map(table_of);
        out.defined = tables.filter(|table| !self.is_known(table)).collect();
        if !out.defined.is_empty() {
            let names = out.defined.iter().cloned().map(Value::String).collect();
            let define = tx
                .query(OBJECT_TABLES)
                .bind(("tables", Value::Array(names)));
            self.run_checked(define).await.map_err(ModelError::Fault)?;
        }

        let (mut looks, mut held) = (0, Vec::with_capacity(change.records.len()));
        for edit in &change.records {
            let records = self.count(tx, &table_of(edit.object)).await?;
            held.push(records);
            if !edit.rules.contains(&Rule::RemoveAll) {
                looks += records;
            }
        }
        let limits = self.model_limits();
        if looks > limits.looks {
            return Err(ModelError::Refused(ModelRefusal::TooLarge {
                what: Budget::Looks,
                records: looks,
                limit: limits.looks,
            }));
        }

        let mut edits = 0;
        let mut done: Vec<(&RecordEdit, Done)> = Vec::new();
        for (edit, records) in change.records.iter().zip(held) {
            let edited = if edit.rules.contains(&Rule::RemoveAll) {
                out.removed.push(table_of(edit.object));
                self.remove_all(tx, edit, records).await?
            } else {
                self.edit_object(tx, edit, &mut edits, limits.edits).await?
            };
            done.push((edit, edited));
        }
        if edits > limits.edits {
            return Err(ModelError::Refused(ModelRefusal::TooLarge {
                what: Budget::Edits,
                records: edits,
                limit: limits.edits,
            }));
        }
        for edit in &change.records {
            for (index, condition) in edit.conditions.iter().enumerate() {
                self.ask(tx, edit.object, index, condition).await?;
            }
        }
        done.retain(|(_, edited)| edited.records > 0);
        out.edited = self.tell(tx, change, written, &done).await?;
        out.defined.retain(|table| !out.removed.contains(table));
        Ok(out)
    }

    async fn count(&self, tx: &Transaction<Db>, table: &str) -> Result<u64, ModelError> {
        let count = tx
            .query("SELECT VALUE count() FROM type::table($t) GROUP ALL")
            .bind(("t", table.to_owned()));
        match self.rows(count).await?.first() {
            Some(count) => as_u64(count, "count()").map_err(ModelError::Fault),
            None => Ok(0),
        }
    }

    /// The rows of the last statement of a query, every statement's error read.
    async fn rows(
        &self,
        query: surrealdb::method::Query<'_, Db>,
    ) -> Result<Vec<Value>, ModelError> {
        let mut results = self.run(query).await.map_err(ModelError::Fault)?;
        let errors = results.take_errors();
        if !errors.is_empty() {
            return Err(classify_state_errors(errors.into_iter().collect(), false).into());
        }
        let last = results.num_statements() - 1;
        let value = results.take::<Value>(last).map_err(db_error);
        value.and_then(into_rows).map_err(ModelError::Fault)
    }

    /// The next records of a table behind `after`, by id, that meet a condition on their stored documents. `data`: what of the document.
    async fn page(
        &self,
        tx: &Transaction<Db>,
        table: &str,
        after: Option<&str>,
        data: &str,
        condition: &str,
    ) -> Result<Vec<Row>, ModelError> {
        let start = match after {
            Some(id) => Bound::Excluded(RecordIdKey::String(id.to_owned())),
            None => Bound::Included(RecordIdKey::String(String::new())),
        };
        // behind every id: they are written with the digits 0 to f
        let end = Bound::Excluded(RecordIdKey::String("g".into()));
        let range = RecordIdKey::Range(Box::new(RecordIdKeyRange { start, end }));
        let read = tx
            .query(format!(
                "SELECT record::id(id) AS id, workspace, rev, {data} AS data FROM $range WHERE {condition} LIMIT $limit"
            ))
            .bind(("range", Value::RecordId(RecordId::new(table.to_owned(), range))))
            .bind(("limit", PAGE as i64));
        let mut page: Vec<Row> = Vec::new();
        let mut last = after.unwrap_or_default().to_owned();
        for row in self.rows(read).await? {
            let Value::Object(row) = row else {
                return Err(damaged(format!("a record of {table} is not an object")));
            };
            let id = get_string(&row, "id").map_err(ModelError::Fault)?;
            if id <= last {
                return Err(damaged(format!("the records of {table} do not come by id")));
            }
            last.clone_from(&id);
            let data = row.get("data").cloned().unwrap_or(Value::None);
            let serde_json::Value::Object(data) = data.into_json_value() else {
                return Err(damaged(format!("the record {id} of {table} has no data")));
            };
            page.push(Row {
                uuid: id
                    .parse()
                    .map_err(|_| damaged(format!("the record {id} of {table} has no uuid")))?,
                id,
                workspace: get_string(&row, "workspace").map_err(ModelError::Fault)?,
                rev: as_u64(row.get("rev").unwrap_or(&Value::None), "rev")
                    .map_err(ModelError::Fault)?,
                data,
            });
        }
        Ok(page)
    }

    /// Applies the rules of one object. `edits` counts for the whole change; above `limit` nothing more is written, only counted.
    async fn edit_object(
        &self,
        tx: &Transaction<Db>,
        edit: &RecordEdit,
        edits: &mut u64,
        limit: u64,
    ) -> Result<Done, ModelError> {
        let table = table_of(edit.object);
        let mut done = Done::default();
        if edit.rules.is_empty() {
            return Ok(done);
        }
        let condition = may_change(&edit.rules);
        let mut occupied: Option<(String, Vec<Uuid>)> = None;
        let mut after: Option<String> = None;
        loop {
            let page = self
                .page(tx, &table, after.as_deref(), "data", &condition)
                .await?;
            let Some(last) = page.last() else { break };
            after = Some(last.id.clone());
            let mut rows: Vec<(String, u64, Value)> = Vec::new();
            for row in page {
                match apply_rules(&row.data, &edit.rules) {
                    Ok(Applied::Edited(data)) => {
                        done.records += 1;
                        *edits += 1;
                        if *edits <= limit && occupied.is_none() {
                            let mut content = Object::new();
                            content.insert("workspace", row.workspace.clone());
                            content.insert("data", serde_json::Value::Object(data).into_value());
                            content.insert("rev", (row.rev + 1) as i64);
                            rows.push((row.id, row.rev + 1, Value::Object(content)));
                        }
                        done.workspace = row.workspace;
                    }
                    Ok(Applied::Untouched | Applied::Removed) => {}
                    Err(found) => {
                        let (key, ids) = occupied.get_or_insert((found.key.clone(), Vec::new()));
                        if *key == found.key && ids.len() < NAMED {
                            ids.push(row.uuid);
                        }
                    }
                }
            }
            if !rows.is_empty() {
                self.write_rows(tx, &table, rows).await?;
            }
        }
        match occupied {
            Some((key, ids)) => Err(ModelError::Refused(ModelRefusal::Occupied {
                object: edit.object,
                key,
                ids,
            })),
            None => Ok(done),
        }
    }

    /// (id, revision, content); what the transaction then holds is read back.
    async fn write_rows(
        &self,
        tx: &Transaction<Db>,
        table: &str,
        rows: Vec<(String, u64, Value)>,
    ) -> Result<(), ModelError> {
        let ids: Vec<Value> = rows
            .iter()
            .map(|(id, _, _)| Value::RecordId(RecordId::new(table.to_owned(), id.clone())))
            .collect();
        let mut meant: BTreeMap<String, u64> = BTreeMap::new();
        let mut contents = Vec::with_capacity(rows.len());
        for ((id, rev, row), record) in rows.into_iter().zip(&ids) {
            meant.insert(id, rev);
            let mut entry = Object::new();
            entry.insert("id", record.clone());
            entry.insert("row", row);
            contents.push(Value::Object(entry));
        }
        let write = tx
            .query("FOR $x IN $rows { UPDATE $x.id CONTENT $x.row RETURN NONE; }")
            .query("SELECT record::id(id) AS id, rev FROM $ids")
            .bind(("rows", Value::Array(contents.into())))
            .bind(("ids", Value::Array(ids.into())));
        let mut found: BTreeMap<String, u64> = BTreeMap::new();
        for row in self.rows(write).await? {
            let Value::Object(row) = row else { continue };
            let rev = as_u64(row.get("rev").unwrap_or(&Value::None), "rev");
            found.insert(
                get_string(&row, "id").map_err(ModelError::Fault)?,
                rev.map_err(ModelError::Fault)?,
            );
        }
        if found != meant {
            return Err(damaged(format!(
                "the records of {table} are not as they were written"
            )));
        }
        Ok(())
    }

    async fn remove_all(
        &self,
        tx: &Transaction<Db>,
        edit: &RecordEdit,
        records: u64,
    ) -> Result<Done, ModelError> {
        let table = table_of(edit.object);
        let one = tx
            .query("SELECT VALUE workspace FROM type::table($t) LIMIT 1")
            .bind(("t", table.clone()));
        let workspace = match self.rows(one).await?.into_iter().next() {
            Some(Value::String(workspace)) => workspace,
            _ => String::new(),
        };
        let remove = tx
            .query("FOR $t IN $tables { REMOVE TABLE $t; }")
            .bind(("tables", Value::Array(vec![Value::String(table)].into())));
        self.run_checked(remove).await.map_err(ModelError::Fault)?;
        Ok(Done { records, workspace })
    }

    /// Asks the records of an object a condition: `Err` names those that do not meet it.
    async fn ask(
        &self,
        tx: &Transaction<Db>,
        object: Uuid,
        index: usize,
        condition: &Condition,
    ) -> Result<(), ModelError> {
        let table = table_of(object);
        let mut keys = BTreeSet::from(["deletedAt"]);
        keys.extend(condition.paths().iter().map(|path| path[0].as_str()));
        let parts: Vec<String> = keys.iter().map(|k| format!("{k}: data.{k}")).collect();
        let data = format!("{{ {} }}", parts.join(", "));
        let narrowed = match condition {
            Condition::NoNulls { path } => empty(&path[0]),
            Condition::NoDuplicates { .. } => "true".to_owned(),
        };
        let mut nulls: Vec<Uuid> = Vec::new();
        let mut same: BTreeMap<Vec<String>, (Vec<serde_json::Value>, Vec<Uuid>)> = BTreeMap::new();
        let mut after: Option<String> = None;
        while nulls.len() < NAMED {
            let page = self
                .page(tx, &table, after.as_deref(), &data, &narrowed)
                .await?;
            let Some(last) = page.last() else { break };
            after = Some(last.id.clone());
            for row in page {
                if condition.broken_by(&row.data) {
                    nulls.push(row.uuid);
                }
                let Some(values) = condition.compared(&row.data) else {
                    continue;
                };
                let key = values.iter().map(|value| compared(value)).collect();
                let (_, ids) = same.entry(key).or_insert_with(|| {
                    let values = values.into_iter().cloned().collect();
                    (values, Vec::new())
                });
                if ids.len() < NAMED {
                    ids.push(row.uuid);
                }
            }
        }
        if !nulls.is_empty() {
            nulls.truncate(NAMED);
            return Err(ModelError::Refused(ModelRefusal::Nulls {
                object,
                condition: index,
                ids: nulls,
            }));
        }
        let several = same.into_values().filter(|(_, ids)| ids.len() > 1);
        match several.min_by_key(|(_, ids)| ids[0]) {
            Some((values, ids)) => Err(ModelError::Refused(ModelRefusal::Duplicates {
                object,
                condition: index,
                values,
                ids,
            })),
            None => Ok(()),
        }
    }

    /// One event per edited object in the log of the records.
    async fn tell(
        &self,
        tx: &Transaction<Db>,
        change: &ModelChange,
        written: &StepWritten,
        done: &[(&RecordEdit, Done)],
    ) -> Result<Vec<EditedObject>, ModelError> {
        if done.is_empty() {
            return Ok(Vec::new());
        }
        let read = tx.query("SELECT VALUE seq FROM crm_meta:store");
        let mut seq = match self.rows(read).await?.first() {
            Some(seq) => as_u64(seq, "crm_meta.seq").map_err(ModelError::Fault)?,
            None => return Err(damaged("the store has no `crm_meta:store`".into())),
        };
        let mut edited = Vec::with_capacity(done.len());
        let mut events = Vec::with_capacity(done.len());
        for (edit, done) in done {
            seq += 1;
            let model = StoredModelEdit {
                version: RULES_VERSION,
                change: change.id.clone(),
                rules: edit.rules.clone(),
                revision_before: change.expect.model_revision,
                revision_after: written.model_revision,
                edited: done.records,
            };
            let model = serde_json::to_value(model).map_err(|e| invalid(e.to_string()))?;
            let mut event = Object::new();
            event.insert("id", Value::RecordId(event_id(&self.origin, seq)));
            event.insert("origin", self.origin.clone());
            event.insert("seq", seq as i64);
            event.insert("batch", change.id.clone());
            event.insert("workspace", done.workspace.clone());
            event.insert("object", edit.object.to_string());
            event.insert("rid", "");
            event.insert("kind", "model");
            event.insert("before", Value::Null);
            event.insert("after", Value::Null);
            event.insert("model", model.into_value());
            event.insert("actor", change.actor.clone().into_value());
            event.insert("at", change.at.clone());
            events.push(Value::Object(event));
            edited.push(EditedObject {
                object: edit.object,
                records: done.records,
                seq,
            });
        }
        let write = tx
            .query("INSERT INTO crm_event $events RETURN NONE")
            .query("UPDATE crm_meta:store SET seq = $seq RETURN NONE")
            .bind(("events", Value::Array(events.into())))
            .bind(("seq", seq as i64));
        self.rows(write).await?;
        Ok(edited)
    }
}
