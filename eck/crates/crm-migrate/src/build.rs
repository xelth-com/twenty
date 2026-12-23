//! Writing the new store: the raw edits of the record tables and of the identity mark on the copy of the live store, then
//! the state, the marks and the seed record through the engine's own store, then the validation of what was written.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{anyhow, bail, Context, Result};
use crm_state::norm::State;
use crm_store::seed::SeedRecord;
use crm_store::{
    read_import_mark, read_seed_record, read_state, ImportMark, StandaloneStore, StateImport,
};
use serde_json::Value;
use surrealdb::engine::local::{Db, SurrealKv};
use surrealdb::types::{Object, RecordId, SurrealValue, Value as DbValue};
use surrealdb::Surreal;
use uuid::Uuid;

use crate::gate::{RecordsPlan, TablePlan};
use crate::input::{
    events_digest, identity_digest, record_table, store_dir, tables, RECORD_TABLE_PREFIX,
};
use crate::refusal::{MigrateError, Refusal};

const NAMESPACE: &str = "eck";
const DATABASE: &str = "crm";
const BATCH: usize = 2000;

/// Copies a store directory, leaving out the `LOCK` file the engine leaves behind (the copy is a new store: nothing holds it;
/// that nothing holds the original is checked before the first copy).
pub fn copy_store(from: &Path, to: &Path) -> Result<()> {
    std::fs::create_dir_all(to).with_context(|| format!("creating {}", to.display()))?;
    for entry in std::fs::read_dir(from).with_context(|| format!("reading {}", from.display()))? {
        let entry = entry?;
        let path = entry.path();
        let target = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_store(&path, &target)?;
        } else if entry.file_name() != "LOCK" {
            std::fs::copy(&path, &target).with_context(|| format!("copying {}", path.display()))?;
        }
    }
    Ok(())
}

/// A directory beside `path`: `<name>.<suffix>`.
pub fn sibling(path: &Path, suffix: &str) -> PathBuf {
    let name = path
        .file_name()
        .map_or_else(|| "store".to_owned(), |n| n.to_string_lossy().into_owned());
    path.with_file_name(format!("{name}.{suffix}"))
}

async fn raw_open(dir: &Path) -> Result<Surreal<Db>> {
    let mut last = None;
    for _ in 0..20 {
        match Surreal::new::<SurrealKv>(store_dir(dir)).await {
            Ok(db) => {
                db.use_ns(NAMESPACE).use_db(DATABASE).await?;
                return Ok(db);
            }
            Err(e) => {
                last = Some(e);
                tokio::time::sleep(Duration::from_millis(500)).await;
            }
        }
    }
    Err(anyhow!(
        "opening {}: {}",
        dir.display(),
        last.map_or_else(String::new, |e| e.to_string())
    ))
}

async fn run(db: &Surreal<Db>, statements: &[String], vars: Object) -> Result<()> {
    let mut answer = db
        .query(statements.join(";\n"))
        .bind(DbValue::Object(vars))
        .await?;
    for (index, statement) in statements.iter().enumerate() {
        answer
            .take::<DbValue>(index)
            .with_context(|| format!("statement `{statement}`"))?;
    }
    Ok(())
}

fn record_row(plan: &TablePlan, id: &str, row: &crate::input::RecordRow) -> DbValue {
    let mut object = Object::new();
    object.insert(
        "id",
        DbValue::RecordId(RecordId::new(plan.table.clone(), id.to_owned())),
    );
    object.insert("workspace", row.workspace.clone());
    object.insert("data", row.data.clone().into_value());
    object.insert("rev", row.rev as i64);
    DbValue::Object(object)
}

/// The table of an object as the engine defines it (`crm_store::schema::OBJECT_TABLES`): the name is built from an object's
/// id, never from text of the stores.
fn define_table(table: &str) -> Vec<String> {
    vec![
        format!("DEFINE TABLE IF NOT EXISTS {table} SCHEMAFULL"),
        format!("DEFINE FIELD IF NOT EXISTS workspace ON {table} TYPE string"),
        format!("DEFINE FIELD IF NOT EXISTS data ON {table} TYPE object FLEXIBLE"),
        format!("DEFINE FIELD IF NOT EXISTS rev ON {table} TYPE int"),
    ]
}

fn checked_table(table: &str) -> Result<()> {
    let hex = table
        .strip_prefix(RECORD_TABLE_PREFIX)
        .ok_or_else(|| anyhow!("{table} is not a record table"))?;
    if hex.len() != 32
        || !hex
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
    {
        bail!("{table} is not a record table");
    }
    Ok(())
}

/// The raw phase: the rows of the touched types, the removed tables, the identity mark. The records journal and the
/// identity tables are not touched.
pub async fn write_records(dir: &Path, plan: &RecordsPlan, auth_mark: Option<Value>) -> Result<()> {
    let db = raw_open(dir).await?;
    for table_plan in &plan.tables {
        checked_table(&table_plan.table)?;
        if table_plan.define {
            run(&db, &define_table(&table_plan.table), Object::new()).await?;
        }
        let gone: Vec<DbValue> = table_plan
            .delete
            .iter()
            .chain(table_plan.write.iter().map(|(id, _)| id))
            .map(|id| DbValue::RecordId(RecordId::new(table_plan.table.clone(), id.clone())))
            .collect();
        for chunk in gone.chunks(BATCH) {
            let mut vars = Object::new();
            vars.insert("gone", DbValue::Array(chunk.to_vec().into()));
            run(&db, &["DELETE $gone RETURN NONE".to_owned()], vars).await?;
        }
        for chunk in table_plan.write.chunks(BATCH) {
            let rows: Vec<DbValue> = chunk
                .iter()
                .map(|(id, row)| record_row(table_plan, id, row))
                .collect();
            let mut vars = Object::new();
            vars.insert("rows", DbValue::Array(rows.into()));
            run(
                &db,
                &[format!(
                    "INSERT INTO {} $rows RETURN NONE",
                    table_plan.table
                )],
                vars,
            )
            .await?;
        }
    }
    for table in &plan.removed_tables {
        checked_table(table)?;
        run(
            &db,
            &[format!("REMOVE TABLE IF EXISTS {table}")],
            Object::new(),
        )
        .await?;
    }
    if let Some(mark) = auth_mark {
        let mut vars = Object::new();
        vars.insert("data", mark.into_value());
        run(
            &db,
            &["UPSERT crm_auth_mark:current SET data = $data RETURN NONE".to_owned()],
            vars,
        )
        .await?;
    }
    drop(db);
    crm_store::wait_until_closed(&store_dir(dir)).await?;
    Ok(())
}

/// What the result must be, as the plan made it.
pub struct Expected {
    pub state: StateImport,
    pub import_mark: ImportMark,
    /// The seed record as written (the upgraded seed's, with the migration named).
    pub seed: SeedRecord,
    /// The upgraded seed's own record, as its import left it: the result's must be the same seed.
    pub seed_before: SeedRecord,
    pub rows_after: BTreeMap<String, u64>,
    pub removed_tables: Vec<String>,
    pub object_ids: Vec<String>,
    pub events: (u64, u64, String),
    pub identity: BTreeMap<&'static str, String>,
}

fn invalid(message: impl Into<String>) -> MigrateError {
    Refusal::new("result-invalid", message).into()
}

/// The tables the result holds.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Validated {
    pub record_tables: Vec<String>,
    pub other_tables: Vec<String>,
}

/// The result as the gateway opens it, checked against what was meant.
pub async fn validate(
    store: &StandaloneStore,
    expected: &Expected,
) -> Result<Validated, MigrateError> {
    let (mark, stored) = read_state(store)
        .await
        .map_err(|e| invalid(format!("the state does not read: {e}")))?;
    if mark.format != crm_state::viewstate::STATE_FORMAT || mark.stale.is_some() {
        return Err(invalid(format!(
            "the state mark has format {} and stale {:?}",
            mark.format, mark.stale
        )));
    }
    let mut want = StateImport::clone(&expected.state);
    let (mut got_entities, mut want_entities) = (stored.entities.clone(), want.entities.clone());
    got_entities.sort();
    want_entities.sort();
    let (mut got_roots, mut want_roots) = (stored.roots.clone(), want.roots.clone());
    got_roots.sort();
    want_roots.sort();
    let key = |row: &crm_state::viewstate::StoredViewRow| (row.kind.clone(), row.id.clone());
    let (mut got_rows, mut want_rows) = (
        stored.view_rows.clone(),
        std::mem::take(&mut want.view_rows),
    );
    got_rows.sort_by_key(key);
    want_rows.sort_by_key(key);
    if got_entities != want_entities
        || got_roots != want_roots
        || got_rows != want_rows
        || stored.hashes != want.hashes
        || stored.control.next_ord != want.control.next_ord
        || stored.control.custom_application_id != want.control.custom_application_id
        || stored.control.field_group_order != want.control.field_group_order
        || mark.revision != want.control.revision
    {
        return Err(invalid("the stored state is not the state that was meant"));
    }
    State::from_stored(stored).map_err(|e| invalid(format!("the state does not load: {e}")))?;

    let found_mark = read_import_mark(store)
        .await
        .map_err(|e| invalid(format!("the import mark does not read: {e}")))?;
    if found_mark.as_ref() != Some(&expected.import_mark) {
        return Err(invalid("the import mark is not the one that was meant"));
    }
    let record = read_seed_record(store)
        .await
        .map_err(|e| invalid(format!("the seed record does not read: {e}")))?
        .ok_or_else(|| invalid("the result holds no seed record"))?;
    if record != expected.seed {
        return Err(invalid("the seed record is not the one that was meant"));
    }
    record.same_seed(&expected.seed_before).map_err(|what| {
        invalid(format!(
            "the seed record is not the upgraded seed's: {what}"
        ))
    })?;

    let found_tables = tables(store).await?;
    for table in &expected.removed_tables {
        if found_tables.contains(table) {
            return Err(invalid(format!(
                "the table {table} of a removed object is still there"
            )));
        }
    }
    let wanted: Vec<String> = expected
        .object_ids
        .iter()
        .map(|id| record_table(id))
        .collect::<Result<_, _>>()?;
    for table in &found_tables {
        if table.starts_with(RECORD_TABLE_PREFIX) && !wanted.contains(table) {
            return Err(invalid(format!(
                "the table {table} is of no object of the new store"
            )));
        }
    }
    for (id, rows) in &expected.rows_after {
        let table = record_table(id)?;
        let counted = if found_tables.contains(&table) {
            let uuid = Uuid::parse_str(id).map_err(|e| anyhow!("{id}: {e}"))?;
            crm_store::count_records(store, uuid).await?
        } else {
            0
        };
        if counted != *rows {
            return Err(invalid(format!(
                "the table of the object {id} holds {counted} rows, {rows} were meant"
            )));
        }
    }
    if events_digest(store).await? != expected.events {
        return Err(invalid("the record journal is not the live store's"));
    }
    if identity_digest(store).await? != expected.identity {
        return Err(invalid("the identity tables are not the live store's"));
    }
    let (record_tables, other_tables) = found_tables
        .into_iter()
        .partition(|table| table.starts_with(RECORD_TABLE_PREFIX));
    Ok(Validated {
        record_tables,
        other_tables,
    })
}
