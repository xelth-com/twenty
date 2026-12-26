//! Edits a COPY of a store the way the engine cannot, to make the stores the refusal runs of `crm-migrate` need (WP-071 stage
//! 2b-2b). Run by `cargo run -p crm-migrate --example store_edit -- <command> --store <dir>`; never part of a build of the engine.
//!
//! * `workflow-run-change`: one `workflowRun` row changed by a native batch (the engine has no native write on that type);
//! * `drop-seed-record`: the seed record deleted (a store that was never recorded);
//! * `stale-state-mark`: the state mark set stale (a forwarded `/metadata` mutation);
//! * `make-view-list <view id>`: the stored row of a view the engine made turned into a view of type LIST (the engine refuses to make one).
//! * `drop-nulls`: every second null key, a part of a composite field too, taken out of the stored records, with no event and no new
//!   revision (WP-087: a field made here is in no older record, and nobody may tell).
//!
//! `<dir>` holds `store/` and `definitions.json`, as `crm-import` leaves them; the store must not be open anywhere.

use std::path::{Path, PathBuf};

use anyhow::{anyhow, bail, Context, Result};
use crm_core::document::{key_entries, KeyKind};
use crm_core::metadata::workspace_from_api_json;
use crm_store::{
    Bindings, Change, Options, RecordKey, ReplaceKind, StandaloneStore, Store, WriteBatch,
};
use serde_json::{json, Value};
use surrealdb::engine::local::SurrealKv;
use surrealdb::Surreal;
use uuid::Uuid;

const AT: &str = "2026-12-03T09:00:00.000000Z";

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (Some(command), Some(flag), Some(dir)) = (args.first(), args.get(1), args.get(2)) else {
        bail!("usage: store_edit <workflow-run-change|drop-seed-record|stale-state-mark|make-view-list <view id>|drop-nulls> --store <dir>");
    };
    let extra = args.get(3).cloned();
    if flag != "--store" {
        bail!("usage: store_edit <command> --store <dir>");
    }
    let dir = PathBuf::from(dir);
    let command = command.clone();
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .thread_stack_size(10 * 1024 * 1024)
        .enable_all()
        .build()?;
    runtime.block_on(async move {
        tokio::spawn(async move {
            match command.as_str() {
                "workflow-run-change" => workflow_run_change(&dir).await,
                "drop-seed-record" => drop_seed_record(&dir).await,
                "stale-state-mark" => stale_state_mark(&dir).await,
                "drop-nulls" => drop_nulls(&dir).await,
                "make-view-list" => make_view_list(&dir, extra.as_deref()).await,
                other => Err(anyhow!("no command {other}")),
            }
        })
        .await
        .context("the command panicked")?
    })
}

async fn open(dir: &Path) -> Result<StandaloneStore> {
    StandaloneStore::open_existing(&dir.join("store"), Options::default())
        .await
        .map_err(|e| anyhow!("opening the store: {e}"))
}

async fn settle(dir: &Path) -> Result<()> {
    crm_store::wait_until_closed(&dir.join("store"))
        .await
        .map_err(|e| anyhow!("{e}"))
}

async fn workflow_run_change(dir: &Path) -> Result<()> {
    let definitions: Value = serde_json::from_slice(&std::fs::read(dir.join("definitions.json"))?)?;
    let object = definitions["objects"]
        .as_array()
        .and_then(|list| list.iter().find(|o| o["nameSingular"] == "workflowRun"))
        .and_then(|o| o["id"].as_str().map(str::to_string))
        .ok_or_else(|| anyhow!("no workflowRun in definitions.json"))?;
    let workspace = definitions["workspaceId"]
        .as_str()
        .ok_or_else(|| anyhow!("no workspaceId in definitions.json"))?
        .to_string();
    let object: Uuid = object.parse()?;
    let store = open(dir).await?;
    let table = format!("crm_r_{}", object.simple());
    let rows = store
        .read(
            &format!("SELECT record::id(id) AS id, rev, data FROM {table} LIMIT 1"),
            Bindings::new(),
        )
        .await
        .map_err(|e| anyhow!("reading a row: {e}"))?;
    let row = rows
        .first()
        .and_then(Value::as_array)
        .and_then(|rows| rows.first())
        .ok_or_else(|| anyhow!("the store holds no workflowRun row"))?;
    let id: Uuid = row["id"]
        .as_str()
        .ok_or_else(|| anyhow!("a row without an id"))?
        .parse()?;
    let rev = row["rev"]
        .as_u64()
        .ok_or_else(|| anyhow!("a row without a revision"))?;
    let mut data = row["data"]
        .as_object()
        .cloned()
        .ok_or_else(|| anyhow!("a row without data"))?;
    data.insert("name".into(), json!("edited by store_edit"));
    store
        .apply(WriteBatch::new(
            AT,
            json!({"source": "MANUAL"}),
            vec![Change::Replace {
                key: RecordKey {
                    workspace: workspace.parse()?,
                    object,
                    id,
                },
                data,
                expect: rev,
                kind: ReplaceKind::Updated,
            }],
        ))
        .await
        .map_err(|e| anyhow!("the change was refused: {e}"))?;
    drop(store);
    settle(dir).await?;
    println!(
        "one workflowRun row changed (revision {rev} -> {})",
        rev + 1
    );
    Ok(())
}

async fn drop_seed_record(dir: &Path) -> Result<()> {
    let db = Surreal::new::<SurrealKv>(dir.join("store")).await?;
    db.use_ns("eck").use_db("crm").await?;
    db.query("DELETE crm_seed:current").await?.check()?;
    drop(db);
    settle(dir).await?;
    println!("the seed record is gone");
    Ok(())
}

async fn make_view_list(dir: &Path, view: Option<&str>) -> Result<()> {
    let view = view.ok_or_else(|| anyhow!("make-view-list needs the id of the view"))?;
    let db = Surreal::new::<SurrealKv>(dir.join("store")).await?;
    db.use_ns("eck").use_db("crm").await?;
    let mut answer = db
        .query("SELECT text FROM crm_state_view_row WHERE kind = 'view' AND row_id = $id")
        .bind(("id", view.to_string()))
        .await?;
    let rows: Vec<Value> = answer.take(0)?;
    let text = rows
        .first()
        .and_then(|row| row["text"].as_str())
        .ok_or_else(|| anyhow!("no stored view {view}"))?;
    let mut row: Value = serde_json::from_str(text)?;
    row["type"] = json!("LIST");
    db.query("UPDATE crm_state_view_row SET text = $text WHERE kind = 'view' AND row_id = $id")
        .bind(("text", serde_json::to_string(&row)?))
        .bind(("id", view.to_string()))
        .await?
        .check()?;
    drop(db);
    settle(dir).await?;
    println!("the view {view} is of type LIST");
    Ok(())
}

async fn drop_nulls(dir: &Path) -> Result<()> {
    let definitions: Value = serde_json::from_slice(&std::fs::read(dir.join("definitions.json"))?)?;
    let workspace = workspace_from_api_json(&definitions).map_err(|e| anyhow!("{e}"))?;
    let db = Surreal::new::<SurrealKv>(dir.join("store")).await?;
    db.use_ns("eck").use_db("crm").await?;
    let (mut nulls, mut taken, mut records) = (0u64, 0u64, 0u64);
    let mut every_second = |value: &Value| {
        nulls += u64::from(value.is_null());
        let goes = value.is_null() && nulls % 2 == 1;
        taken += u64::from(goes);
        !goes
    };
    for object in workspace.objects() {
        let composites: Vec<String> = key_entries(object)
            .into_iter()
            .filter(|entry| entry.kind == KeyKind::Composite)
            .map(|entry| entry.key)
            .collect();
        let table = crm_store::table_of(object.id);
        let mut answer = db
            .query("SELECT record::id(id) AS id, data FROM type::table($t)")
            .bind(("t", table.clone()))
            .await?;
        // an object that was not imported has no table
        let Ok(rows) = answer.take::<Vec<Value>>(0) else {
            continue;
        };
        let mut thinned = Vec::with_capacity(rows.len());
        for mut row in rows {
            if let Some(data) = row["data"].as_object_mut() {
                data.retain(|_, value| every_second(value));
                for key in &composites {
                    if let Some(parts) = data.get_mut(key).and_then(Value::as_object_mut) {
                        parts.retain(|_, value| every_second(value));
                    }
                }
            }
            thinned.push(row);
        }
        records += thinned.len() as u64;
        for some in thinned.chunks(500) {
            db.query("FOR $r IN $rows { UPDATE type::record($t, $r.id) SET data = $r.data RETURN NONE; }")
                .bind(("t", table.clone()))
                .bind(("rows", some.to_vec()))
                .await?
                .check()?;
        }
    }
    drop(db);
    settle(dir).await?;
    println!("{taken} null keys taken out of {records} records");
    Ok(())
}

async fn stale_state_mark(dir: &Path) -> Result<()> {
    let store = open(dir).await?;
    store
        .mark_state_stale(AT, "a forwarded /metadata mutation: updateView")
        .await
        .map_err(|e| anyhow!("marking the state stale: {e}"))?;
    drop(store);
    settle(dir).await?;
    println!("the state mark is stale");
    Ok(())
}
