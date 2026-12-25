//! WP-087, unknown U4: how many record edits, each with its event, one transaction on SurrealKV bears, and for how
//! long other writes wait meanwhile; the same edits with one event for all of them; a pass over the table that finds nothing,
//! and the removal of a full table. Probes, not contract tests:
//! `#[ignore]`d, run by name in a release build, nothing asserted about time.
//!
//! ```text
//! cargo test --release --workspace --test edit_probe -- --ignored --nocapture --test-threads 1 probe_edits_01000
//! ```

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use crm_store::{
    Bindings, Change, Data, IndexSpec, IndexState, Options, RecordKey, ReplaceKind,
    StandaloneStore, Store, WriteBatch,
};
use serde_json::{json, Value};
use surrealdb::engine::local::SurrealKv;
use surrealdb::types::SurrealValue;
use surrealdb::Surreal;
use uuid::Uuid;

const EDITED: u64 = 2;
const OTHER: u64 = 3;
/// A size is edited again (the next revision) until this much time has gone, at most three times.
const ENOUGH: Duration = Duration::from_secs(40);

fn uuid(n: u64) -> Uuid {
    format!("20202020-0000-4000-8000-{n:012}").parse().unwrap()
}

fn key(object: u64, id: u64) -> RecordKey {
    RecordKey {
        workspace: uuid(1),
        object: uuid(object),
        id: uuid(id),
    }
}

/// About a kilobyte of JSON: what a person of the demo workspace holds.
fn person(n: u64, round: u64) -> Data {
    let value = json!({
        "id": uuid(n).to_string(),
        "name": { "firstName": format!("First{}", n % 977), "lastName": format!("Last{}", n % 1301) },
        "emails": { "primaryEmail": format!("person{n}@example.dev"), "additionalEmails": [] },
        "phones": { "primaryPhoneNumber": format!("{:09}", n), "primaryPhoneCountryCode": "FR",
                    "primaryPhoneCallingCode": "+33", "additionalPhones": [] },
        "linkedinLink": { "primaryLinkLabel": "", "primaryLinkUrl": format!("https://example.dev/in/{n}"), "secondaryLinks": [] },
        "xLink": { "primaryLinkLabel": "", "primaryLinkUrl": "", "secondaryLinks": [] },
        "createdBy": { "source": "IMPORT", "workspaceMemberId": null, "name": "Importer", "context": {} },
        "updatedBy": { "source": "MANUAL", "workspaceMemberId": uuid(77).to_string(), "name": "Editor", "context": {} },
        "createdAt": format!("2026-11-21T09:{:02}:{:02}.{:03}Z", (n / 60) % 60, n % 60, n % 1000),
        "updatedAt": format!("2026-11-21T1{}:{:02}:{:02}.{:03}Z", round, (n / 60) % 60, n % 60, n % 1000),
        "deletedAt": null,
        "city": format!("City{}", n % 211),
        "jobTitle": "Engineer",
        "avatarUrl": "",
        "position": n as f64 + 0.5,
        "companyId": uuid(1_000_000 + n % 600).to_string(),
        "added": format!("value {round}")
    });
    match value {
        Value::Object(map) => map,
        _ => unreachable!(),
    }
}

fn batch(changes: Vec<Change>) -> WriteBatch {
    WriteBatch {
        at: "2026-12-25T09:30:00.000000Z".to_string(),
        actor: json!({ "workspaceMemberId": "m1" }),
        changes,
    }
}

async fn open_at(path: &Path) -> StandaloneStore {
    let options = Options {
        query_timeout: Duration::from_secs(110),
    };
    crm_store::wait_until_closed(path).await.unwrap();
    StandaloneStore::open(path, options).await.unwrap()
}

/// The records go in around the store, in bulk, at revision 1 and without events.
async fn seed(path: &Path, records: u64) {
    {
        let store = StandaloneStore::open(path, Options::default())
            .await
            .unwrap();
        store.ensure_object(uuid(1), uuid(EDITED)).await.unwrap();
        store.ensure_object(uuid(1), uuid(OTHER)).await.unwrap();
    }
    crm_store::wait_until_closed(path).await.unwrap();
    let raw = Surreal::new::<SurrealKv>(path.to_path_buf()).await.unwrap();
    raw.use_ns("eck").use_db("crm").await.unwrap();
    let table = key(EDITED, 1).table();
    for from in (1..=records).step_by(1000) {
        let rows: Vec<Value> = (from..(from + 1000).min(records + 1))
            .map(|n| {
                json!({ "id": uuid(n).to_string(), "workspace": uuid(1).to_string(), "rev": 1,
                        "data": person(n, 0) })
            })
            .collect();
        raw.query("INSERT INTO $t $rows RETURN NONE")
            .bind(("t", table.clone()))
            .bind(("rows", Value::Array(rows).into_value()))
            .await
            .unwrap()
            .check()
            .unwrap();
    }
    drop(raw);
    crm_store::wait_until_closed(path).await.unwrap();
}

fn create_other(n: u64) -> WriteBatch {
    batch(vec![Change::Create {
        key: key(OTHER, n),
        data: person(n, 0),
    }])
}

/// Peak and present resident memory of this process, in MiB.
fn memory() -> String {
    let status = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    let of = |name: &str| {
        status
            .lines()
            .find_map(|line| line.strip_prefix(name))
            .and_then(|rest| rest.split_whitespace().next()?.parse::<u64>().ok())
            .map_or_else(|| "?".to_string(), |kib| (kib / 1024).to_string())
    };
    format!("{} MiB now, {} at most", of("VmRSS:"), of("VmHWM:"))
}

async fn edits(records: u64, indexes: &'static [&'static [&'static str]]) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("store");
    seed(&path, records).await;
    let store = Arc::new(open_at(&path).await);
    for path in indexes {
        let spec = IndexSpec {
            paths: vec![path.iter().map(|s| s.to_string()).collect()],
        };
        while store.ensure_index(uuid(EDITED), &spec).await.unwrap() != IndexState::Ready {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }
    let mut alone = Vec::new();
    for n in 1..=20 {
        let at = Instant::now();
        store.apply(create_other(n)).await.unwrap();
        alone.push(at.elapsed());
    }
    alone.sort();
    println!(
        "{records} records, {} indexes; one other write alone: median {:.1?}; {}",
        indexes.len(),
        alone[alone.len() / 2],
        memory()
    );

    let started = Instant::now();
    for round in 1..=3u64 {
        if started.elapsed() > ENOUGH {
            break;
        }
        let changes = (1..=records)
            .map(|n| Change::Replace {
                key: key(EDITED, n),
                data: person(n, round),
                expect: round,
                kind: ReplaceKind::Updated,
            })
            .collect();
        let big = batch(changes);

        let done = Arc::new(AtomicBool::new(false));
        let reader = tokio::spawn({
            let (store, done) = (store.clone(), done.clone());
            async move {
                let mut worst = Duration::ZERO;
                while !done.load(Ordering::Relaxed) {
                    let at = Instant::now();
                    store
                        .read("SELECT VALUE seq FROM crm_meta:store", Bindings::new())
                        .await
                        .unwrap();
                    worst = worst.max(at.elapsed());
                    tokio::time::sleep(Duration::from_millis(20)).await;
                }
                worst
            }
        });
        let other = tokio::spawn({
            let store = store.clone();
            async move {
                tokio::time::sleep(Duration::from_millis(20)).await;
                let at = Instant::now();
                let applied = store.apply(create_other(100 + round)).await.unwrap();
                (at.elapsed(), applied.first_seq)
            }
        });
        let at = Instant::now();
        let outcome = store.apply(big).await;
        let took = at.elapsed();
        done.store(true, Ordering::Relaxed);
        let (waited, seq) = other.await.unwrap();
        let read = reader.await.unwrap();
        match outcome {
            Ok(applied) => {
                assert_eq!(applied.last_seq - applied.first_seq + 1, records);
                println!(
                    "  round {round}: {took:.2?} for the edit ({:.0} us a record); the other write waited {waited:.2?} ({}); slowest read meanwhile {read:.1?}; {}",
                    took.as_secs_f64() * 1e6 / records as f64,
                    if seq > applied.last_seq { "after it" } else { "before it" },
                    memory()
                );
            }
            Err(e) => {
                println!("  round {round}: refused after {took:.2?}: {e}; the other write waited {waited:.2?}; {}", memory());
                break;
            }
        }
    }
}

/// The same edits without an event per record, as `change_model` would make them (the store has no such call yet, so
/// around it): `in_rust` reads the rows, writes them back whole and reads the revisions, as `apply` does; otherwise
/// the database applies the rule. The other writes would wait for the whole of it: the store's lock is held.
async fn edits_with_one_event(records: u64, in_rust: bool) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("store");
    seed(&path, records).await;
    let raw = Surreal::new::<SurrealKv>(path.clone()).await.unwrap();
    raw.use_ns("eck").use_db("crm").await.unwrap();
    let table = key(EDITED, 1).table();
    println!(
        "{records} records, one event, the rule applied by {}; {}",
        if in_rust {
            "this process"
        } else {
            "the database"
        },
        memory()
    );
    let started = Instant::now();
    for round in 1..=3u64 {
        if started.elapsed() > ENOUGH {
            break;
        }
        let at = Instant::now();
        let tx = raw.clone().begin().await.unwrap();
        if in_rust {
            let mut read = tx
                .query("SELECT record::id(id) AS id, rev, workspace, data FROM type::table($t)")
                .bind(("t", table.clone()))
                .await
                .unwrap();
            let Value::Array(rows) = read
                .take::<surrealdb::types::Value>(0)
                .unwrap()
                .into_json_value()
            else {
                panic!("rows");
            };
            assert_eq!(rows.len() as u64, records);
            let rows: Vec<Value> = rows
                .into_iter()
                .map(|mut row| {
                    row["rev"] = json!(row["rev"].as_u64().unwrap() + 1);
                    row["data"]["added"] = json!(format!("value {round}"));
                    json!({ "id": row["id"].take(), "row": { "rev": row["rev"].take(),
                            "workspace": row["workspace"].take(), "data": row["data"].take() } })
                })
                .collect();
            tx.query(
                "FOR $x IN $rows { UPDATE type::record($t, $x.id) CONTENT $x.row RETURN NONE; }",
            )
            .bind(("t", table.clone()))
            .bind(("rows", Value::Array(rows).into_value()))
            .await
            .unwrap()
            .check()
            .unwrap();
        } else {
            tx.query("UPDATE type::table($t) SET data.added = $value, rev += 1 RETURN NONE")
                .bind(("t", table.clone()))
                .bind(("value", format!("value {round}")))
                .await
                .unwrap()
                .check()
                .unwrap();
        }
        let mut back = tx
            .query("SELECT VALUE count() FROM type::table($t) WHERE rev = $rev AND data.added = $value GROUP ALL")
            .bind(("t", table.clone()))
            .bind(("rev", round as i64 + 1))
            .bind(("value", format!("value {round}")))
            .await
            .unwrap();
        let back = back
            .take::<surrealdb::types::Value>(0)
            .unwrap()
            .into_json_value();
        assert!(back.to_string().contains(&records.to_string()), "{back}");
        tx.commit().await.unwrap();
        let took = at.elapsed();
        println!(
            "  round {round}: {took:.2?} ({:.0} us a record); {}",
            took.as_secs_f64() * 1e6 / records as f64,
            memory()
        );
    }
}

/// What a change costs that edits nothing, a pass over the table for a key no record holds and one for values held twice; and what it
/// costs to remove the table.
async fn looks_and_removal(records: u64) {
    const NOTHING: &str = "SELECT VALUE record::id(id) FROM type::table($t) WHERE data.gone != NONE AND data.gone != NULL";
    const TWICE: &str = "SELECT * FROM (SELECT data.emails.primaryEmail AS mail, count() AS held FROM type::table($t) GROUP BY mail) WHERE held > 1";
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("store");
    seed(&path, records).await;
    let raw = Surreal::new::<SurrealKv>(path.clone()).await.unwrap();
    raw.use_ns("eck").use_db("crm").await.unwrap();
    let table = key(EDITED, 1).table();
    println!("{records} records, nothing edited; {}", memory());
    for (what, statement) in [
        ("a key nobody holds", NOTHING),
        ("values held twice", TWICE),
    ] {
        for round in 1..=3 {
            let at = Instant::now();
            let tx = raw.clone().begin().await.unwrap();
            let mut read = tx
                .query(statement)
                .bind(("t", table.clone()))
                .await
                .unwrap();
            let found = read
                .take::<surrealdb::types::Value>(0)
                .unwrap()
                .into_json_value();
            assert_eq!(found, json!([]), "{what}");
            tx.commit().await.unwrap();
            println!(
                "  {what}, round {round}: {:.2?}; {}",
                at.elapsed(),
                memory()
            );
        }
    }
    let at = Instant::now();
    let tx = raw.clone().begin().await.unwrap();
    tx.query(format!("REMOVE TABLE {table}"))
        .await
        .unwrap()
        .check()
        .unwrap();
    let removed = at.elapsed();
    tx.commit().await.unwrap();
    println!(
        "  the table removed: {removed:.2?}, with the commit {:.2?}; {}",
        at.elapsed(),
        memory()
    );
    let mut info = raw.query("INFO FOR DB").await.unwrap();
    let info = info
        .take::<surrealdb::types::Value>(0)
        .unwrap()
        .into_json_value();
    assert!(info["tables"].get(&table).is_none(), "{table}");
}

const INDEXES: [&[&str]; 3] = [&["createdAt"], &["position"], &["name", "lastName"]];

fn run(records: u64) {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(4)
        .thread_stack_size(10 * 1024 * 1024)
        .enable_all()
        .build()
        .unwrap();
    let spawn = |body: std::pin::Pin<Box<dyn std::future::Future<Output = ()> + Send>>| {
        runtime.block_on(async { tokio::spawn(body).await.unwrap() });
    };
    spawn(Box::pin(looks_and_removal(records)));
    spawn(Box::pin(edits_with_one_event(records, false)));
    spawn(Box::pin(edits_with_one_event(records, true)));
    spawn(Box::pin(edits(records, &INDEXES[..0])));
    spawn(Box::pin(edits(records, &INDEXES[..])));
}

#[test]
#[ignore = "WP-087 probe: run by name with --ignored --nocapture, release build"]
fn probe_edits_01000() {
    run(1_000);
}

#[test]
#[ignore = "WP-087 probe: run by name with --ignored --nocapture, release build"]
fn probe_edits_10000() {
    run(10_000);
}

#[test]
#[ignore = "WP-087 probe: run by name with --ignored --nocapture, release build"]
fn probe_edits_50000() {
    run(50_000);
}
