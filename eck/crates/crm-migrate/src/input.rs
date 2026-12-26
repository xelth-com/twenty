//! Reading a store of the migration: a directory that holds `store/` (SurrealKV) and `definitions.json`, opened as the
//! gateway opens it (`StandaloneStore::open_existing`), and the parts of it the migration compares.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{anyhow, bail, Context, Result};
use crm_state::viewstate::StoredState;
use crm_store::seed::{canonical_text, Digester};
use crm_store::{
    read_import_mark, read_model_row, read_seed_record, read_state, read_state_locales, Bindings,
    ImportMark, Options, SeedRecord, StandaloneStore, StateMark, Store,
};
use serde_json::Value;
use uuid::Uuid;

use crate::hop_v2_59_to_v2_74::new_part_of;
use crate::refusal::Refusal;

pub const RECORD_TABLE_PREFIX: &str = "crm_r_";

/// A row of a record table: its workspace, its revision, its data.
#[derive(Debug, Clone, PartialEq)]
pub struct RecordRow {
    pub workspace: String,
    pub rev: u64,
    pub data: Value,
}

/// An opened store and what the migration reads of it at once.
pub struct Input {
    pub dir: PathBuf,
    pub label: &'static str,
    pub store: StandaloneStore,
    pub definitions: Value,
    pub state_mark: StateMark,
    pub state: StoredState,
    /// (locale, its texts), in the order of the locales' names.
    pub locales: Vec<(String, String)>,
    pub seed: Option<SeedRecord>,
    pub import_mark: Option<ImportMark>,
    /// The model was changed in this store: its `definitions.json` is the old one.
    pub model_changed: bool,
}

pub fn store_dir(dir: &Path) -> PathBuf {
    dir.join("store")
}

/// The stores a directory can be: `store/manifest` and `definitions.json` are there.
pub fn check_is_a_store(dir: &Path, label: &str) -> Result<(), Refusal> {
    if !store_dir(dir).join("manifest").exists() || !dir.join("definitions.json").is_file() {
        return Err(Refusal::new(
            "not-a-store",
            format!(
                "the {label} {} holds no store (`store/manifest`) or no `definitions.json`: nothing is created",
                dir.display()
            ),
        ));
    }
    Ok(())
}

/// Opens a store directory that is a copy: the engine writes to what it opens.
pub async fn open_input(dir: &Path, label: &'static str) -> Result<Input> {
    let store = open_store(dir).await?;
    let text = std::fs::read(dir.join("definitions.json"))
        .with_context(|| format!("reading the definitions of the {label}"))?;
    let definitions: Value = serde_json::from_slice(&text)
        .with_context(|| format!("the definitions of the {label} are not JSON"))?;
    let (state_mark, state) = read_state(&store)
        .await
        .with_context(|| format!("reading the state of the {label}"))?;
    let locales = read_state_locales(&store)
        .await
        .with_context(|| format!("reading the locales of the {label}"))?;
    let seed = read_seed_record(&store)
        .await
        .with_context(|| format!("reading the seed record of the {label}"))?;
    let import_mark = read_import_mark(&store)
        .await
        .with_context(|| format!("reading the import mark of the {label}"))?;
    let model_row = read_model_row(&store)
        .await
        .with_context(|| format!("reading the row beside the model of the {label}"))?;
    Ok(Input {
        dir: dir.to_path_buf(),
        label,
        store,
        definitions,
        state_mark,
        state,
        locales,
        seed,
        import_mark,
        model_changed: model_row.is_some(),
    })
}

pub async fn open_store(dir: &Path) -> Result<StandaloneStore> {
    let mut last = None;
    // the engine of a store that was just dropped finishes shutting down in the background
    for _ in 0..20 {
        match StandaloneStore::open_existing(
            &store_dir(dir),
            Options {
                query_timeout: Duration::from_secs(600),
            },
        )
        .await
        {
            Ok(store) => return Ok(store),
            Err(e) => {
                last = Some(e);
                tokio::time::sleep(Duration::from_millis(500)).await;
            }
        }
    }
    Err(anyhow!(
        "opening the store at {}: {}",
        dir.display(),
        last.map_or_else(String::new, |e| e.to_string())
    ))
}

/// The objects of the definitions: id -> singular name, and every field id.
pub struct Definitions {
    pub objects: BTreeMap<String, String>,
    pub fields: BTreeSet<String>,
    /// The composite fields that gain a part on the hop, by object id: name and type.
    pub composites: BTreeMap<String, Vec<(String, String)>>,
    /// The fields a row of an object stores, by object id: id, name and type.
    pub stored: BTreeMap<String, BTreeSet<(String, String, String)>>,
    /// The columns of an object that name a record, by object id.
    pub pointers: BTreeMap<String, BTreeSet<String>>,
    pub workspace: String,
}

pub fn definitions_of(document: &Value) -> Result<Definitions> {
    let list = |key: &str| -> Result<&Vec<Value>> {
        document
            .get(key)
            .and_then(Value::as_array)
            .ok_or_else(|| anyhow!("definitions.json has no `{key}` list"))
    };
    let mut objects = BTreeMap::new();
    for object in list("objects")? {
        let id = object.get("id").and_then(Value::as_str);
        let name = object.get("nameSingular").and_then(Value::as_str);
        let (Some(id), Some(name)) = (id, name) else {
            bail!("an object of definitions.json has no id or no nameSingular");
        };
        objects.insert(id.to_owned(), name.to_owned());
    }
    let mut fields = BTreeSet::new();
    let mut composites: BTreeMap<String, Vec<(String, String)>> = BTreeMap::new();
    let mut stored: BTreeMap<String, BTreeSet<(String, String, String)>> = BTreeMap::new();
    let mut pointers: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for field in list("fields")? {
        let id = field
            .get("id")
            .and_then(Value::as_str)
            .ok_or_else(|| anyhow!("a field of definitions.json has no id"))?;
        fields.insert(id.to_owned());
        let text = |key: &str| field.get(key).and_then(Value::as_str).unwrap_or_default();
        if field["settings"]["relationType"] != "ONE_TO_MANY" {
            stored
                .entry(text("objectMetadataId").to_owned())
                .or_default()
                .insert((
                    id.to_owned(),
                    text("name").to_owned(),
                    text("type").to_owned(),
                ));
        }
        if let Some(column) = field["settings"]["joinColumnName"].as_str() {
            pointers
                .entry(text("objectMetadataId").to_owned())
                .or_default()
                .insert(column.to_owned());
        }
        if new_part_of(text("type")).is_some() {
            composites
                .entry(text("objectMetadataId").to_owned())
                .or_default()
                .push((text("name").to_owned(), text("type").to_owned()));
        }
    }
    let workspace = document
        .get("workspaceId")
        .and_then(Value::as_str)
        .ok_or_else(|| anyhow!("definitions.json has no workspaceId"))?
        .to_owned();
    Ok(Definitions {
        objects,
        fields,
        composites,
        stored,
        pointers,
        workspace,
    })
}

fn rows_of(answer: &Value) -> &[Value] {
    answer.as_array().map(Vec::as_slice).unwrap_or_default()
}

/// The tables of the database (`INFO FOR DB`).
pub async fn tables(store: &dyn Store) -> Result<BTreeSet<String>> {
    let answers = store.read("INFO FOR DB", Bindings::new()).await?;
    let info = answers
        .first()
        .ok_or_else(|| anyhow!("INFO FOR DB answered nothing"))?;
    Ok(info
        .get("tables")
        .and_then(Value::as_object)
        .map(|tables| tables.keys().cloned().collect())
        .unwrap_or_default())
}

/// The record table of an object id (`crm_r_` and 32 hex digits).
pub fn record_table(object_id: &str) -> Result<String> {
    let id = Uuid::parse_str(object_id).map_err(|_| anyhow!("{object_id} is not an object id"))?;
    Ok(crm_store::table_of(id))
}

/// Every row of a record table by record id.
pub async fn read_records(store: &dyn Store, table: &str) -> Result<BTreeMap<String, RecordRow>> {
    let mut bindings = Bindings::new();
    bindings.insert("crm_table".into(), Value::String(table.to_owned()));
    let answers = store
        .read(
            "SELECT record::id(id) AS id, workspace, rev, data FROM type::table($crm_table)",
            bindings,
        )
        .await
        .with_context(|| format!("reading {table}"))?;
    let mut out = BTreeMap::new();
    for row in answers.first().map(rows_of).unwrap_or_default() {
        let id = row
            .get("id")
            .and_then(Value::as_str)
            .ok_or_else(|| anyhow!("a row of {table} has no id"))?;
        out.insert(
            id.to_owned(),
            RecordRow {
                workspace: row
                    .get("workspace")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_owned(),
                rev: row.get("rev").and_then(Value::as_u64).unwrap_or(0),
                data: row.get("data").cloned().unwrap_or(Value::Null),
            },
        );
    }
    Ok(out)
}

/// A key that names a hash, a secret, a password or a token is shown as `set` or `unset`: the comparison of two stores'
/// identity never holds a hash.
pub fn masked(value: &Value) -> Value {
    match value {
        Value::Object(map) => Value::Object(
            map.iter()
                .map(|(key, inner)| {
                    let lower = key.to_lowercase();
                    let secret = ["hash", "secret", "password", "token"]
                        .iter()
                        .any(|word| lower.contains(word));
                    let shown = if secret {
                        match inner {
                            Value::Null => Value::String("unset".into()),
                            Value::String(text) if text.is_empty() => Value::String("unset".into()),
                            _ => Value::String("set".into()),
                        }
                    } else {
                        masked(inner)
                    };
                    (key.clone(), shown)
                })
                .collect(),
        ),
        Value::Array(list) => Value::Array(list.iter().map(masked).collect()),
        other => other.clone(),
    }
}

/// The rows of an identity table, secrets masked, by id.
pub async fn identity_rows(store: &dyn Store, table: &str) -> Result<BTreeMap<String, Value>> {
    let answers = store
        .read(
            &format!("SELECT record::id(id) AS id, * FROM {table}"),
            Bindings::new(),
        )
        .await
        .with_context(|| format!("reading {table}"))?;
    let mut out = BTreeMap::new();
    for row in answers.first().map(rows_of).unwrap_or_default() {
        let id = row
            .get("id")
            .and_then(Value::as_str)
            .ok_or_else(|| anyhow!("a row of {table} has no id"))?;
        out.insert(id.to_owned(), masked(row));
    }
    Ok(out)
}

/// The identity tables, whole, digested: equal or different is all anyone sees of a hash.
pub const IDENTITY_TABLES: [&str; 6] = [
    "crm_auth_user",
    "crm_auth_membership",
    "crm_auth_session",
    "crm_auth_login_token",
    "crm_auth_api_key",
    "crm_auth_attempt",
];

pub async fn identity_digest(store: &dyn Store) -> Result<BTreeMap<&'static str, String>> {
    let mut out = BTreeMap::new();
    for table in IDENTITY_TABLES {
        let answers = store
            .read(
                &format!("SELECT record::id(id) AS rid, * FROM {table}"),
                Bindings::new(),
            )
            .await
            .with_context(|| format!("reading {table}"))?;
        let mut digester = Digester::default();
        for row in answers.first().map(rows_of).unwrap_or_default() {
            let id = row.get("rid").and_then(Value::as_str).unwrap_or("");
            digester.push(id, canonical_text(row));
        }
        let part = digester.finish(true);
        out.insert(
            table,
            format!("{}:{}", part.count, part.content.unwrap_or_default()),
        );
    }
    Ok(out)
}

/// The record journal, whole, digested; with its length and its last sequence.
pub async fn events_digest(store: &dyn Store) -> Result<(u64, u64, String)> {
    let last = crm_store::seed::read_watermark(store).await?.records;
    let mut digester = Digester::default();
    let mut after = 0u64;
    while after < last {
        let mut bindings = Bindings::new();
        bindings.insert("after".into(), Value::from(after));
        bindings.insert("until".into(), Value::from(after + 5000));
        let answers = store
            .read(
                "SELECT seq, origin, batch, workspace, object, rid, kind, before, after, actor, at                  FROM crm_event WHERE seq > $after AND seq <= $until",
                bindings,
            )
            .await?;
        for row in answers.first().map(rows_of).unwrap_or_default() {
            let seq = row.get("seq").and_then(Value::as_u64).unwrap_or(0);
            digester.push(format!("{seq:020}"), canonical_text(row));
        }
        after += 5000;
    }
    let part = digester.finish(true);
    Ok((part.count, last, part.content.unwrap_or_default()))
}
