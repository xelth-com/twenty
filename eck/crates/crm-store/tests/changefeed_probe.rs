//! WP-069: two probes of the engine's change feed (`CHANGEFEED`, `SHOW CHANGES`) on the store's real write path.
//! They are probes, not contract tests: both are `#[ignore]`d and run by name, with the output shown:
//!
//! ```text
//! cargo test -p crm-store --test changefeed_probe -- --ignored --nocapture probe_one_transaction_one_versionstamp
//! cargo test -p crm-store --test changefeed_probe -- --ignored --nocapture probe_what_the_feed_costs
//! ```
//!
//! (a) a table of an object and the event table defined with `CHANGEFEED 1h`, then the store's own `apply` writing
//! records and their events in one transaction each: does `SHOW CHANGES ... SINCE` give a record and its event
//! under ONE versionstamp, and a whole batch as one change set?
//!
//! (b) what the feed costs: 400 single creates and 10 batches of sixty creates on a table with seven indexes,
//! with no feed, with `CHANGEFEED 1h`, with `CHANGEFEED 1h INCLUDE ORIGINAL`, and with the feed on the event
//! table as well; the same records in every run, three runs of each, the variants interleaved. Run in
//! `--release` for numbers comparable to the write bars; a debug build gives the ratio only.
//! Nothing is asserted about time.

use std::path::Path;
use std::time::{Duration, Instant};

use crm_store::{
    Change, Data, IndexSpec, IndexState, Options, RecordKey, StandaloneStore, Store, StoreError,
    WriteBatch,
};
use serde_json::{json, Value};
use surrealdb::engine::local::{Db, SurrealKv};
use surrealdb::types::Value as SurrealJson;
use surrealdb::Surreal;
use uuid::Uuid;

fn run<F>(body: F)
where
    F: std::future::Future<Output = ()> + Send + 'static,
{
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(4)
        .thread_stack_size(10 * 1024 * 1024)
        .enable_all()
        .build()
        .unwrap();
    runtime.block_on(async {
        if let Err(e) = tokio::spawn(body).await {
            std::panic::resume_unwind(e.into_panic());
        }
    });
}

const AT: &str = "2026-11-21T09:30:00.000000Z";

fn uuid(n: u64) -> Uuid {
    format!("20202020-0000-4000-8000-{n:012}").parse().unwrap()
}

fn key(id: u64) -> RecordKey {
    RecordKey {
        workspace: uuid(1),
        object: uuid(2),
        id: uuid(id),
    }
}

fn data(value: Value) -> Data {
    match value {
        Value::Object(map) => map,
        other => panic!("not an object: {other}"),
    }
}

/// A record shaped like a person of the corpus; every field the seven indexes use is in it.
fn person(n: u64) -> Value {
    json!({
        "name": { "firstName": format!("First{}", n % 977), "lastName": format!("Last{}", n % 1301) },
        "city": format!("City{}", n % 211),
        "createdAt": format!("2026-11-21T09:{:02}:{:02}.{:03}Z", (n / 60) % 60, n % 60, n % 1000),
        "updatedAt": format!("2026-11-21T10:{:02}:{:02}.{:03}Z", (n / 60) % 60, n % 60, n % 1000),
        "email": format!("person{n}@example.dev"),
        "position": n as f64 + 0.5,
        "jobTitle": "Engineer",
        "linkedin": { "primaryLinkLabel": "", "primaryLinkUrl": "" },
        "deletedAt": null
    })
}

fn create(n: u64) -> Change {
    Change::Create {
        key: key(n),
        data: data(person(n)),
    }
}

fn batch(changes: Vec<Change>) -> WriteBatch {
    WriteBatch {
        at: AT.to_string(),
        actor: json!({ "workspaceMemberId": "m1" }),
        changes,
    }
}

async fn open_at(path: &Path) -> Result<StandaloneStore, StoreError> {
    let mut attempts = 0;
    loop {
        match StandaloneStore::open(path, Options::default()).await {
            Err(StoreError::Unavailable(m))
                if attempts < 100 && (m.contains("os error") || m.contains("lock")) =>
            {
                attempts += 1;
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
            other => return other,
        }
    }
}

async fn raw_kv(path: &Path) -> Surreal<Db> {
    let mut attempts = 0;
    let db = loop {
        match Surreal::new::<SurrealKv>(path.to_path_buf()).await {
            Ok(db) => break db,
            Err(_) if attempts < 100 => {
                attempts += 1;
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
            Err(e) => panic!("cannot open {}: {e}", path.display()),
        }
    };
    db.use_ns("eck").use_db("crm").await.unwrap();
    db
}

/// The answer of statement `i` of `sql`, as JSON.
async fn raw_json(db: &Surreal<Db>, sql: &str, i: usize) -> Value {
    let mut res = db.query(sql).await.unwrap();
    res.take::<SurrealJson>(i).unwrap().into_json_value()
}

/// Defines the feeds around the store (it defines its tables `IF NOT EXISTS`, so these definitions stand).
async fn predefine(path: &Path, record_feed: Option<&str>, event_feed: bool) {
    let table = key(3).table();
    let mut sql = String::new();
    if let Some(clause) = record_feed {
        sql.push_str(&format!(
            "DEFINE TABLE IF NOT EXISTS {table} SCHEMAFULL {clause};\n"
        ));
    }
    if event_feed {
        sql.push_str("DEFINE TABLE IF NOT EXISTS crm_event SCHEMAFULL CHANGEFEED 1h;\n");
    }
    if sql.is_empty() {
        return;
    }
    {
        let raw = raw_kv(path).await;
        raw.query(sql).await.unwrap().check().unwrap();
    }
    tokio::time::sleep(Duration::from_millis(300)).await;
}

async fn one_transaction_one_versionstamp() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("store");
    let table = key(3).table();
    predefine(&path, Some("CHANGEFEED 1h"), true).await;

    let (first, second) = {
        let s = open_at(&path).await.unwrap();
        // Batch 1: three creates (three records, three events) in one transaction.
        let a = s
            .apply(batch(vec![create(10), create(11), create(12)]))
            .await
            .unwrap();
        // Batch 2: one create (a record and its event).
        let b = s.apply(batch(vec![create(13)])).await.unwrap();
        (a, b)
    };
    println!(
        "event seqs of batch 1: {}..{}; of batch 2: {}..{}",
        first.first_seq, first.last_seq, second.first_seq, second.last_seq
    );
    tokio::time::sleep(Duration::from_millis(300)).await;

    let raw = raw_kv(&path).await;
    let records = raw_json(&raw, &format!("SHOW CHANGES FOR TABLE {table} SINCE 0"), 0).await;
    let events = raw_json(&raw, "SHOW CHANGES FOR TABLE crm_event SINCE 0", 0).await;
    println!(
        "SHOW CHANGES FOR TABLE {table} SINCE 0:\n{}",
        serde_json::to_string_pretty(&records).unwrap()
    );
    println!(
        "SHOW CHANGES FOR TABLE crm_event SINCE 0:\n{}",
        serde_json::to_string_pretty(&events).unwrap()
    );

    // One entry of the feed = one versionstamp = the changes of one transaction.
    let stamps = |v: &Value| -> Vec<Value> {
        v.as_array()
            .unwrap()
            .iter()
            .map(|e| e["versionstamp"].clone())
            .collect()
    };
    let sizes = |v: &Value| -> Vec<usize> {
        v.as_array()
            .unwrap()
            .iter()
            .map(|e| e["changes"].as_array().unwrap().len())
            .collect()
    };
    println!(
        "record table: versionstamps {:?}, changes per versionstamp {:?}",
        stamps(&records),
        sizes(&records)
    );
    println!(
        "event table:  versionstamps {:?}, changes per versionstamp {:?}",
        stamps(&events),
        sizes(&events)
    );
    // The table definition (apply defines the object table in its own transaction) may add an entry of its own;
    // compare the entries that carry rows.
    let with_rows = |v: &Value| -> Vec<(Value, usize)> {
        v.as_array()
            .unwrap()
            .iter()
            .filter(|e| {
                e["changes"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|c| c.get("define_table").is_none())
            })
            .map(|e| {
                (
                    e["versionstamp"].clone(),
                    e["changes"].as_array().unwrap().len(),
                )
            })
            .collect()
    };
    let r = with_rows(&records);
    let e = with_rows(&events);
    println!("entries with rows: record table {r:?}; event table {e:?}");
    assert_eq!(
        r, e,
        "the record table and the event table do not agree on versionstamps and set sizes"
    );
    assert_eq!(r.iter().map(|x| x.1).collect::<Vec<_>>(), vec![3, 1]);
}

struct Variant {
    name: &'static str,
    record_feed: Option<&'static str>,
    event_feed: bool,
}

const VARIANTS: [Variant; 4] = [
    Variant {
        name: "no feed",
        record_feed: None,
        event_feed: false,
    },
    Variant {
        name: "CHANGEFEED 1h",
        record_feed: Some("CHANGEFEED 1h"),
        event_feed: false,
    },
    Variant {
        name: "CHANGEFEED 1h INCLUDE ORIGINAL",
        record_feed: Some("CHANGEFEED 1h INCLUDE ORIGINAL"),
        event_feed: false,
    },
    Variant {
        name: "CHANGEFEED 1h on record + event table",
        record_feed: Some("CHANGEFEED 1h"),
        event_feed: true,
    },
];

fn seven_indexes() -> Vec<IndexSpec> {
    [
        vec!["name", "firstName"],
        vec!["name", "lastName"],
        vec!["city"],
        vec!["createdAt"],
        vec!["updatedAt"],
        vec!["email"],
        vec!["position"],
    ]
    .into_iter()
    .map(|p| IndexSpec {
        paths: vec![p.into_iter().map(String::from).collect()],
    })
    .collect()
}

/// (seconds of 400 single creates, seconds of 10 batches of sixty), on a fresh store.
async fn measure(variant: &Variant) -> (f64, f64) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("store");
    predefine(&path, variant.record_feed, variant.event_feed).await;
    let s = open_at(&path).await.unwrap();
    s.ensure_object(uuid(1), uuid(2)).await.unwrap();
    for spec in seven_indexes() {
        s.ensure_index(uuid(2), &spec).await.unwrap();
    }
    loop {
        let states = s.indexes(uuid(2)).await.unwrap();
        if states.len() == 7 && states.iter().all(|(_, st)| *st == IndexState::Ready) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let started = Instant::now();
    for n in 1..=400u64 {
        s.apply(batch(vec![create(n)])).await.unwrap();
    }
    let singles = started.elapsed().as_secs_f64();
    let started = Instant::now();
    for b in 0..10u64 {
        let changes: Vec<Change> = (0..60).map(|i| create(1_000 + b * 60 + i)).collect();
        s.apply(batch(changes)).await.unwrap();
    }
    let batches = started.elapsed().as_secs_f64();
    (singles, batches)
}

async fn what_the_feed_costs() {
    println!("release build: {}", !cfg!(debug_assertions));
    let mut results: Vec<Vec<(f64, f64)>> = VARIANTS.iter().map(|_| Vec::new()).collect();
    for rep in 1..=3 {
        for (i, variant) in VARIANTS.iter().enumerate() {
            let (singles, batches) = measure(variant).await;
            println!(
                "run {rep} {:<40} 400 creates {:8.3} s ({:7.2} ms each)   10 batches of 60 {:8.3} s ({:7.1} ms each)",
                variant.name,
                singles,
                singles * 1000.0 / 400.0,
                batches,
                batches * 100.0
            );
            results[i].push((singles, batches));
        }
    }
    let median = |mut v: Vec<f64>| {
        v.sort_by(|a, b| a.partial_cmp(b).unwrap());
        v[v.len() / 2]
    };
    let base_s = median(results[0].iter().map(|r| r.0).collect());
    let base_b = median(results[0].iter().map(|r| r.1).collect());
    println!("medians of three, ratio to no feed:");
    for (i, variant) in VARIANTS.iter().enumerate() {
        let s = median(results[i].iter().map(|r| r.0).collect());
        let b = median(results[i].iter().map(|r| r.1).collect());
        println!(
            "  {:<40} create {:7.2} ms (x{:.2})   batch of 60 {:7.1} ms (x{:.2})",
            variant.name,
            s * 1000.0 / 400.0,
            s / base_s,
            b * 100.0,
            b / base_b
        );
    }
}

#[test]
#[ignore = "WP-069 probe: run by name with --ignored --nocapture"]
fn probe_one_transaction_one_versionstamp() {
    run(one_transaction_one_versionstamp());
}

#[test]
#[ignore = "WP-069 probe: run by name with --ignored --nocapture"]
fn probe_what_the_feed_costs() {
    run(what_the_feed_costs());
}
