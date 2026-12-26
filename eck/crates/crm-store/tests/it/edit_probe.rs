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

use crm_core::model_edit::{Condition, RecordEdit, Rule};
use crm_state::viewstate::{StoredControl, STATE_FORMAT};
use crm_store::model::{ModelChange, ModelExpected, ModelLimits, ModelRow, StateRows};
use crm_store::{
    read_state_mark, Bindings, Change, Data, IndexSpec, IndexState, Options, RecordKey,
    ReplaceKind, StandaloneStore, StateImport, Store, WriteBatch,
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
    WriteBatch::new(
        "2026-12-25T09:30:00.000000Z",
        json!({ "workspaceMemberId": "m1" }),
        changes,
    )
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

const STATE: &str = "2026-12-25T09:30:00.000000Z";

async fn hold_state(store: &StandaloneStore) {
    let import = StateImport {
        format: STATE_FORMAT,
        entities: vec![(
            "Object".into(),
            "o1".into(),
            json!({ "id": "o1" }).to_string(),
        )],
        roots: vec![],
        view_rows: vec![],
        hashes: vec![],
        control: StoredControl::default(),
        reference: "Twenty v2.74.0".into(),
        source: "http://127.0.0.1:3700".into(),
        at: STATE.into(),
        left_out: vec![],
        locales: vec![],
    };
    store.replace_state(import).await.unwrap();
}

async fn change_of(store: &StandaloneStore, edit: RecordEdit) -> ModelChange {
    let mark = read_state_mark(store).await.unwrap().unwrap();
    let revision = mark.revision + 1;
    let object = json!({ "id": "o1", "changed": revision }).to_string();
    ModelChange {
        id: format!("change {revision}"),
        at: STATE.into(),
        actor: json!({}),
        expect: ModelExpected {
            generation: mark.generation,
            revision: mark.revision,
            model_revision: mark.model_revision,
        },
        state: StateRows {
            put_entities: vec![("Object".into(), "o1".into(), object)],
            remove_entities: vec![],
            put_roots: vec![],
            remove_roots: vec![],
            put_rows: vec![],
            remove_rows: vec![],
            locales: vec![],
            hashes: vec![],
            control: StoredControl {
                revision,
                ..StoredControl::default()
            },
            view_rows: 0,
        },
        model: Some(ModelRow::default()),
        tables: vec![],
        records: vec![edit],
    }
}

/// `change_model` itself: rules that edit every record, passes that edit none, and the removal of the table; and how long another write
/// waits for each.
async fn changes(records: u64) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("store");
    seed(&path, records).await;
    let store = Arc::new(open_at(&path).await);
    hold_state(&store).await;
    let (edits, looks) = (u64::MAX, u64::MAX);
    store.set_model_limits(ModelLimits { edits, looks });
    let vip = || "vip".to_owned();
    let fill = Rule::Fill {
        key: vip(),
        value: json!(false),
    };
    let nobody = Rule::Drop { key: "gone".into() };
    let mail = ["emails", "primaryEmail"].map(str::to_owned).to_vec();
    let unique = Condition::NoDuplicates {
        paths: vec![mail],
        live_only: true,
    };
    let steps = [
        ("edits: a key filled", vec![fill], vec![], records),
        (
            "edits: a key dropped",
            vec![Rule::Drop { key: vip() }],
            vec![],
            records,
        ),
        ("looks: a key nobody holds", vec![nobody], vec![], 0),
        ("looks: values held twice", vec![], vec![unique], 0),
        ("the table removed", vec![Rule::RemoveAll], vec![], records),
    ];
    println!("{records} records, change_model; {}", memory());
    for (n, (what, rules, conditions, edited)) in (1..).zip(steps) {
        let edit = RecordEdit {
            object: uuid(EDITED),
            rules,
            conditions,
        };
        let change = change_of(&store, edit).await;
        let other = tokio::spawn({
            let store = store.clone();
            async move {
                tokio::time::sleep(Duration::from_millis(20)).await;
                let at = Instant::now();
                store.apply(create_other(n)).await.unwrap();
                at.elapsed()
            }
        });
        let at = Instant::now();
        let written = store.change_model(change).await.unwrap();
        let took = at.elapsed();
        let waited = other.await.unwrap();
        assert_eq!(written.edited.first().map_or(0, |e| e.records), edited);
        println!(
            "  {what}: {took:.2?} ({:.0} us a record); the other write waited {waited:.2?}; {}",
            took.as_secs_f64() * 1e6 / records as f64,
            memory()
        );
    }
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
    spawn(Box::pin(changes(records)));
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
