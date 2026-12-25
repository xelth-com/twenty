use std::collections::BTreeMap;
use std::path::Path;

use anyhow::{anyhow, Context, Result};
use serde_json::Value;
use surrealdb::engine::local::{Db, SurrealKv};
use surrealdb::types::Value as DbValue;
use surrealdb::Surreal;

use crate::snapshot::{
    Snapshot, PART_DEFINITIONS, PART_IDENTITY, PART_RECORDS, PART_ROOTS, PART_STATE_ENTITIES,
    PART_VIEW_ROWS,
};

const NAMESPACE: &str = "eck";
const DATABASE: &str = "crm";
const RECORD_TABLE_PREFIX: &str = "crm_r_";

/// A store as a directory made by the importer: `<dir>/store` (SurrealKV) and `<dir>/definitions.json`. Opens the
/// store as found, no format check; **open a copy**, the engine may write to what it opens.
pub async fn load_dir(dir: &Path, label: &str) -> Result<Snapshot> {
    let store = dir.join("store");
    if !store.join("manifest").exists() {
        return Err(anyhow!(
            "there is no store at {}: no `manifest` (nothing is created)",
            store.display()
        ));
    }
    let definitions = match std::fs::read_to_string(dir.join("definitions.json")) {
        Ok(text) => Some(
            serde_json::from_str::<Value>(&text)
                .with_context(|| format!("{}: not JSON", dir.join("definitions.json").display()))?,
        ),
        Err(_) => None,
    };
    let db = Surreal::new::<SurrealKv>(store.clone())
        .await
        .with_context(|| format!("opening {}", store.display()))?;
    load_from_db(&db, definitions.as_ref(), label).await
}

/// Reads every part from an open database (the tests use an in-memory one).
pub async fn load_from_db(
    db: &Surreal<Db>,
    definitions: Option<&Value>,
    label: &str,
) -> Result<Snapshot> {
    db.use_ns(NAMESPACE).use_db(DATABASE).await?;
    let mut snapshot = Snapshot::new(label);

    let info = query(db, "INFO FOR DB", None).await?;
    let table_names: Vec<String> = info
        .first()
        .and_then(|v| v.get("tables"))
        .and_then(Value::as_object)
        .map(|tables| tables.keys().cloned().collect())
        .unwrap_or_default();
    for table in &table_names {
        let counted = query(
            db,
            "SELECT count() AS n FROM type::table($t) GROUP ALL",
            Some(table),
        )
        .await?;
        let n = counted
            .first()
            .and_then(|v| v.get("n"))
            .and_then(Value::as_u64)
            .unwrap_or(0);
        snapshot.tables.insert(table.clone(), n as usize);
    }
    let has = |name: &str| table_names.iter().any(|t| t == name);

    let object_names = load_definitions(&mut snapshot, definitions);

    // records: one table per object, named by the object's id
    for table in table_names
        .iter()
        .filter(|t| t.starts_with(RECORD_TABLE_PREFIX))
    {
        let hex = &table[RECORD_TABLE_PREFIX.len()..];
        let object = uuid_from_hex(hex);
        let name = object
            .as_ref()
            .and_then(|id| object_names.get(id))
            .cloned()
            .unwrap_or_else(|| hex.to_string());
        let ty = format!("record:{name}");
        let rows = query(
            db,
            "SELECT record::id(id) AS id, workspace, rev, data FROM type::table($t)",
            Some(table),
        )
        .await?;
        for row in rows {
            let id = text_of(row.get("id"));
            let mut flat = match row.get("data") {
                Some(Value::Object(map)) => map.clone(),
                _ => serde_json::Map::new(),
            };
            flat.insert(
                "$workspace".into(),
                row.get("workspace").cloned().unwrap_or(Value::Null),
            );
            flat.insert(
                "$rev".into(),
                row.get("rev").cloned().unwrap_or(Value::Null),
            );
            snapshot.put(PART_RECORDS, &ty, &id, Value::Object(flat));
        }
    }

    if has("crm_state_entity") {
        for row in query(
            db,
            "SELECT type_name, entity_id, doc FROM crm_state_entity",
            None,
        )
        .await?
        {
            snapshot.put(
                PART_STATE_ENTITIES,
                &text_of(row.get("type_name")),
                &text_of(row.get("entity_id")),
                parsed(row.get("doc")),
            );
        }
    }
    if has("crm_state_root") {
        for row in query(db, "SELECT field, args, top FROM crm_state_root", None).await? {
            snapshot.put(
                PART_ROOTS,
                &text_of(row.get("field")),
                &text_of(row.get("args")),
                parsed(row.get("top")),
            );
        }
    }
    if has("crm_state_view_row") {
        for row in query(
            db,
            "SELECT kind, row_id, ord, text FROM crm_state_view_row",
            None,
        )
        .await?
        {
            let mut flat = match parsed(row.get("text")) {
                Value::Object(map) => map,
                other => {
                    let mut map = serde_json::Map::new();
                    map.insert("$text".into(), other);
                    map
                }
            };
            flat.insert(
                "$ord".into(),
                row.get("ord").cloned().unwrap_or(Value::Null),
            );
            snapshot.put(
                PART_VIEW_ROWS,
                &text_of(row.get("kind")),
                &text_of(row.get("row_id")),
                Value::Object(flat),
            );
        }
    }

    // identity: never a hash, a secret or a token in the snapshot (see `redact`)
    for (table, ty, columns) in [
        ("crm_auth_user", "user", "email, email_key"),
        (
            "crm_auth_membership",
            "membership",
            "user_id, workspace_id, member_id, live_key",
        ),
        ("crm_auth_api_key", "api_key", "created_at"),
    ] {
        if !has(table) {
            continue;
        }
        let rows = query(
            db,
            &format!("SELECT record::id(id) AS id, {columns}, data FROM type::table($t)"),
            Some(table),
        )
        .await?;
        for row in rows {
            let id = text_of(row.get("id"));
            let mut flat = serde_json::Map::new();
            if let Value::Object(map) = &row {
                for (key, value) in map {
                    if key != "id" && key != "data" {
                        flat.insert(key.clone(), value.clone());
                    }
                }
            }
            flat.insert(
                "data".into(),
                redact(row.get("data").unwrap_or(&Value::Null)),
            );
            snapshot.put(PART_IDENTITY, ty, &id, Value::Object(flat));
        }
    }

    // single documents
    for (table, text_column) in [
        ("crm_import_mark", None),
        ("crm_state_mark", None),
        ("crm_auth_mark", None),
        ("crm_state_control", Some("text")),
        ("crm_state_locale", Some("text")),
        ("crm_meta", None),
    ] {
        if !has(table) {
            continue;
        }
        for row in query(
            db,
            "SELECT record::id(id) AS rid, * FROM type::table($t)",
            Some(table),
        )
        .await?
        {
            let id = text_of(row.get("rid"));
            let mut document = match text_column {
                Some(column) => parsed(row.get(column)),
                None => match row.get("data") {
                    Some(data) => data.clone(),
                    None => row.clone(),
                },
            };
            if let Value::Object(map) = &mut document {
                map.remove("id");
                map.remove("rid");
            }
            snapshot.marks.insert(format!("{table}:{id}"), document);
        }
    }
    Ok(snapshot)
}

/// Loads the definitions part; returns the object names by id (lower-case hyphenated) for naming record tables.
fn load_definitions(
    snapshot: &mut Snapshot,
    definitions: Option<&Value>,
) -> BTreeMap<String, String> {
    let mut names = BTreeMap::new();
    let Some(document) = definitions else {
        return names;
    };
    let list = |key: &str| -> Vec<Value> {
        document
            .get(key)
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default()
    };
    for object in list("objects") {
        let id = text_of(object.get("id"));
        names.insert(id.clone(), text_of(object.get("nameSingular")));
        snapshot.put(PART_DEFINITIONS, "object", &id, object);
    }
    for mut field in list("fields") {
        let id = text_of(field.get("id"));
        // the object's name beside its id: a field is the same field when its object and its name are
        let object_name = names
            .get(&text_of(field.get("objectMetadataId")))
            .cloned()
            .unwrap_or_default();
        if let Value::Object(map) = &mut field {
            map.insert("$objectNameSingular".into(), Value::String(object_name));
        }
        snapshot.put(PART_DEFINITIONS, "field", &id, field);
    }
    for application in list("applications") {
        let id = text_of(application.get("id"));
        snapshot.put(PART_DEFINITIONS, "application", &id, application);
    }
    names
}

fn uuid_from_hex(hex: &str) -> Option<String> {
    if hex.len() != 32 || !hex.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    Some(format!(
        "{}-{}-{}-{}-{}",
        &hex[0..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..32]
    ))
}

fn text_of(value: Option<&Value>) -> String {
    match value {
        Some(Value::String(s)) => s.clone(),
        Some(Value::Null) | None => String::new(),
        Some(other) => other.to_string(),
    }
}

/// A stored text column read as JSON; a text that is not JSON stays a string.
fn parsed(value: Option<&Value>) -> Value {
    match value {
        Some(Value::String(text)) => {
            serde_json::from_str(text).unwrap_or_else(|_| Value::String(text.clone()))
        }
        Some(other) => other.clone(),
        None => Value::Null,
    }
}

/// A key that names a hash, a secret, a password or a token is shown as `set` or `unset`, never as its value.
fn redact(value: &Value) -> Value {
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
                            Value::String(s) if s.is_empty() => Value::String("unset".into()),
                            _ => Value::String("set".into()),
                        }
                    } else {
                        redact(inner)
                    };
                    (key.clone(), shown)
                })
                .collect(),
        ),
        Value::Array(list) => Value::Array(list.iter().map(redact).collect()),
        other => other.clone(),
    }
}

async fn query(db: &Surreal<Db>, statement: &str, table: Option<&str>) -> Result<Vec<Value>> {
    let mut prepared = db.query(statement);
    if let Some(table) = table {
        prepared = prepared.bind(("t", table.to_string()));
    }
    let mut answer = prepared
        .await
        .with_context(|| format!("query `{statement}`"))?;
    let value: DbValue = answer
        .take(0)
        .with_context(|| format!("reading the answer of `{statement}`"))?;
    Ok(match value.into_json_value() {
        Value::Array(rows) => rows,
        Value::Null => Vec::new(),
        other => vec![other],
    })
}
