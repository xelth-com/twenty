//! Executed tests of `crm-store` against a real embedded SurrealDB 4.0.0.
//!
//! Tests 1-17 check the store's contract; the `observed_*` tests (test 18)
//! assert what the database was seen to do, so that a database version that
//! behaves differently fails them. `eck/docs/notes/surrealdb-4-observed.md`
//! names the test behind every observation.

use std::sync::Arc;
use std::time::Duration;

use crm_store::{
    object_range, object_source, Applied, Bindings, Change, ConflictReason, Data, EventKind,
    Options, RecordKey, ReplaceKind, StandaloneStore, Store, StoreError, WriteBatch,
    KEY_PROJECTION,
};
use serde_json::{json, Value};
use surrealdb::engine::local::{Db, Mem, SurrealKv};
use surrealdb::Surreal;
use uuid::Uuid;

/// The SDK asks for runtime threads with a large stack (its docs say 10 MiB;
/// on 2 MiB test threads a debug build overflows - see the observations
/// file). Every test body runs as a task on such a runtime.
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

/// One `#[test]` per async test body, each run by [`run`].
macro_rules! tests {
    ($($name:ident),* $(,)?) => {
        mod t {
            $(
                #[test]
                fn $name() {
                    super::run(super::$name());
                }
            )*
        }
    };
}

const AT: &str = "2026-11-18T09:30:00.000000Z";

fn uuid(n: u64) -> Uuid {
    format!("20202020-0000-4000-8000-{n:012}").parse().unwrap()
}

fn key(workspace: u64, object: u64, id: u64) -> RecordKey {
    RecordKey {
        workspace: uuid(workspace),
        object: uuid(object),
        id: uuid(id),
    }
}

fn data(value: Value) -> Data {
    match value {
        Value::Object(map) => map,
        other => panic!("not an object: {other}"),
    }
}

fn bindings(value: Value) -> Bindings {
    data(value)
}

fn batch(changes: Vec<Change>) -> WriteBatch {
    WriteBatch {
        at: AT.to_string(),
        actor: json!({ "workspaceMemberId": "m1" }),
        changes,
    }
}

fn create(k: RecordKey, d: Value) -> Change {
    Change::Create {
        key: k,
        data: data(d),
    }
}

fn replace(k: RecordKey, d: Value, expect: u64, kind: ReplaceKind) -> Change {
    Change::Replace {
        key: k,
        data: data(d),
        expect,
        kind,
    }
}

/// A second, raw handle on a SurrealKV directory the store has closed: since
/// WP-045 `read` is confined to reads, a test that has to PLANT something in
/// the database goes around the store.
async fn raw_kv(path: &std::path::Path) -> Surreal<Db> {
    let db = Surreal::new::<SurrealKv>(path.to_path_buf()).await.unwrap();
    db.use_ns("eck").use_db("crm").await.unwrap();
    db
}

async fn store() -> StandaloneStore {
    StandaloneStore::in_memory(Options::default())
        .await
        .unwrap()
}

async fn apply(s: &dyn Store, changes: Vec<Change>) -> Applied {
    s.apply(batch(changes)).await.unwrap()
}

/// The one row with this key, as `{id, workspace, object, rid, data, rev}`.
async fn row(s: &dyn Store, k: &RecordKey) -> Option<Value> {
    let q = format!("SELECT {KEY_PROJECTION}, workspace, object, rid, data, rev FROM type::record('crm_record', $id)");
    let out = s
        .read(&q, bindings(json!({ "id": k.to_id() })))
        .await
        .unwrap();
    let rows = out[0].as_array().unwrap();
    assert!(rows.len() <= 1);
    rows.first().cloned()
}

async fn row_count(s: &dyn Store) -> usize {
    let out = s
        .read(
            "SELECT VALUE record::id(id) FROM crm_record",
            Bindings::new(),
        )
        .await
        .unwrap();
    out[0].as_array().unwrap().len()
}

async fn event_count(s: &dyn Store) -> usize {
    let out = s
        .read(
            "SELECT VALUE record::id(id) FROM crm_event",
            Bindings::new(),
        )
        .await
        .unwrap();
    out[0].as_array().unwrap().len()
}

async fn meta_seq(s: &dyn Store) -> u64 {
    let out = s
        .read("SELECT VALUE seq FROM crm_meta:store", Bindings::new())
        .await
        .unwrap();
    out[0][0].as_u64().unwrap()
}

/// Round-trips `value` as `data.v` of a fresh row and returns what came back.
async fn round_trip(value: Value) -> Value {
    let s = store().await;
    let k = key(1, 2, 3);
    apply(&s, vec![create(k, json!({ "v": value }))]).await;
    row(&s, &k).await.unwrap()["data"]["v"].clone()
}

// 1
async fn create_and_read_back() {
    let s = store().await;
    let k = key(1, 2, 3);
    let d = json!({ "id": k.id.to_string(), "name": { "firstName": "Ada", "lastName": "L" }, "companyId": null });
    let applied = apply(&s, vec![create(k, d.clone())]).await;
    assert_eq!(
        applied,
        Applied {
            revisions: vec![Some(1)],
            first_seq: 1,
            last_seq: 1
        }
    );

    let r = row(&s, &k).await.unwrap();
    assert_eq!(r["id"], json!(k.to_id()));
    assert_eq!(r["workspace"], json!(k.workspace.to_string()));
    assert_eq!(r["object"], json!(k.object.to_string()));
    assert_eq!(r["rid"], json!(k.id.to_string()));
    assert_eq!(r["data"], d);
    assert_eq!(r["rev"], json!(1));

    let events = s.events_after(0, 100).await.unwrap();
    assert_eq!(events.len(), 1);
    let e = &events[0];
    assert_eq!(e.kind, EventKind::Created);
    assert_eq!(e.key, k);
    assert_eq!(e.seq, 1);
    assert_eq!(e.origin, s.origin());
    assert_eq!(e.before, None);
    assert_eq!(e.after, Some(data(d)));
    assert_eq!(e.actor, json!({ "workspaceMemberId": "m1" }));
    assert_eq!(e.at, AT);
    assert!(Uuid::parse_str(&e.batch).is_ok());
}

// 2
async fn replace_row() {
    let s = store().await;
    let k = key(1, 2, 3);
    let first = json!({ "name": "first", "deletedAt": null });
    let second = json!({ "name": "second", "deletedAt": null });
    apply(&s, vec![create(k, first.clone())]).await;
    let applied = apply(
        &s,
        vec![replace(k, second.clone(), 1, ReplaceKind::Updated)],
    )
    .await;
    assert_eq!(applied.revisions, vec![Some(2)]);
    let r = row(&s, &k).await.unwrap();
    assert_eq!(r["rev"], json!(2));
    assert_eq!(r["data"], second);

    let e = &s.events_after(1, 100).await.unwrap()[0];
    assert_eq!(e.kind, EventKind::Updated);
    assert_eq!(e.before, Some(data(first)));
    assert_eq!(e.after, Some(data(second.clone())));

    let deleted = json!({ "name": "second", "deletedAt": "2026-11-18T09:31:00.000Z" });
    apply(
        &s,
        vec![replace(k, deleted.clone(), 2, ReplaceKind::Deleted)],
    )
    .await;
    let restored = json!({ "name": "second", "deletedAt": null });
    apply(
        &s,
        vec![replace(k, restored.clone(), 3, ReplaceKind::Restored)],
    )
    .await;
    let events = s.events_after(2, 100).await.unwrap();
    assert_eq!(events.len(), 2);
    assert_eq!(events[0].kind, EventKind::Deleted);
    assert_eq!(events[0].before, Some(data(second)));
    assert_eq!(events[0].after, Some(data(deleted.clone())));
    assert_eq!(events[1].kind, EventKind::Restored);
    assert_eq!(events[1].before, Some(data(deleted)));
    assert_eq!(events[1].after, Some(data(restored)));
    assert_eq!(row(&s, &k).await.unwrap()["rev"], json!(4));
}

// 3
async fn remove() {
    let s = store().await;
    let k = key(1, 2, 3);
    let d = json!({ "name": "gone soon" });
    apply(&s, vec![create(k, d.clone())]).await;
    let applied = apply(&s, vec![Change::Remove { key: k, expect: 1 }]).await;
    assert_eq!(applied.revisions, vec![None]);
    assert_eq!(row(&s, &k).await, None);
    assert_eq!(row_count(&s).await, 0);
    let e = &s.events_after(1, 100).await.unwrap()[0];
    assert_eq!(e.kind, EventKind::Destroyed);
    assert_eq!(e.before, Some(data(d)));
    assert_eq!(e.after, None);
}

// 4
async fn create_twice() {
    let s = store().await;
    let k = key(1, 2, 3);
    apply(&s, vec![create(k, json!({ "n": 1 }))]).await;
    let err = s
        .apply(batch(vec![create(k, json!({ "n": 2 }))]))
        .await
        .unwrap_err();
    let StoreError::Conflict(conflicts) = err else {
        panic!("expected a conflict, got {err:?}")
    };
    assert_eq!(conflicts.len(), 1);
    assert_eq!(conflicts[0].index, 0);
    assert_eq!(conflicts[0].key, k);
    assert_eq!(conflicts[0].reason, ConflictReason::AlreadyExists);
    assert_eq!(row_count(&s).await, 1);
    assert_eq!(event_count(&s).await, 1);
    assert_eq!(row(&s, &k).await.unwrap()["data"], json!({ "n": 1 }));
}

// 5
async fn stale_revision() {
    let s = store().await;
    let k = key(1, 2, 3);
    apply(&s, vec![create(k, json!({ "n": 1 }))]).await;
    apply(
        &s,
        vec![replace(k, json!({ "n": 2 }), 1, ReplaceKind::Updated)],
    )
    .await;
    let err = s
        .apply(batch(vec![replace(
            k,
            json!({ "n": 3 }),
            1,
            ReplaceKind::Updated,
        )]))
        .await
        .unwrap_err();
    let StoreError::Conflict(conflicts) = err else {
        panic!("expected a conflict, got {err:?}")
    };
    assert_eq!(
        conflicts[0].reason,
        ConflictReason::RevisionMismatch {
            expected: 1,
            found: 2
        }
    );
    let r = row(&s, &k).await.unwrap();
    assert_eq!(r["rev"], json!(2));
    assert_eq!(r["data"], json!({ "n": 2 }));
    assert_eq!(row_count(&s).await, 1);
    assert_eq!(event_count(&s).await, 2);
}

// 6
async fn missing() {
    let s = store().await;
    let k = key(1, 2, 3);
    for change in [
        replace(k, json!({}), 1, ReplaceKind::Updated),
        Change::Remove { key: k, expect: 1 },
    ] {
        let err = s.apply(batch(vec![change])).await.unwrap_err();
        let StoreError::Conflict(conflicts) = err else {
            panic!("expected a conflict, got {err:?}")
        };
        assert_eq!(conflicts.len(), 1);
        assert_eq!(conflicts[0].reason, ConflictReason::Missing);
    }
    assert_eq!(row_count(&s).await, 0);
    assert_eq!(event_count(&s).await, 0);
}

// 7
async fn all_or_nothing() {
    let s = store().await;
    let existing = key(1, 2, 9);
    apply(&s, vec![create(existing, json!({ "n": 0 }))]).await;
    let err = s
        .apply(batch(vec![
            create(key(1, 2, 3), json!({ "n": 1 })),
            create(key(1, 2, 4), json!({ "n": 2 })),
            create(existing, json!({ "n": 3 })),
        ]))
        .await
        .unwrap_err();
    assert!(matches!(err, StoreError::Conflict(ref c) if c.len() == 1 && c[0].index == 2));
    assert_eq!(row_count(&s).await, 1);
    assert_eq!(row(&s, &key(1, 2, 3)).await, None);
    assert_eq!(row(&s, &key(1, 2, 4)).await, None);
    assert_eq!(event_count(&s).await, 1);
    assert_eq!(meta_seq(&s).await, 1);
    // The sequence continues where it was.
    let applied = apply(&s, vec![create(key(1, 2, 3), json!({}))]).await;
    assert_eq!((applied.first_seq, applied.last_seq), (2, 2));
}

// 8
async fn every_conflict_is_reported() {
    let s = store().await;
    let a = key(1, 2, 3);
    apply(&s, vec![create(a, json!({}))]).await;
    let err = s
        .apply(batch(vec![
            create(key(1, 2, 4), json!({})),
            create(a, json!({})),
            create(key(1, 2, 5), json!({})),
            Change::Remove {
                key: key(1, 2, 6),
                expect: 1,
            },
        ]))
        .await
        .unwrap_err();
    let StoreError::Conflict(conflicts) = err else {
        panic!("expected a conflict, got {err:?}")
    };
    assert_eq!(conflicts.len(), 2);
    assert_eq!(conflicts[0].index, 1);
    assert_eq!(conflicts[0].key, a);
    assert_eq!(conflicts[0].reason, ConflictReason::AlreadyExists);
    assert_eq!(conflicts[1].index, 3);
    assert_eq!(conflicts[1].key, key(1, 2, 6));
    assert_eq!(conflicts[1].reason, ConflictReason::Missing);
    assert_eq!(row_count(&s).await, 1);
    assert_eq!(event_count(&s).await, 1);
}

// 9
async fn same_id_elsewhere() {
    let s = store().await;
    let here = key(1, 2, 3);
    let other_object = key(1, 4, 3);
    let other_workspace = key(5, 2, 3);
    apply(
        &s,
        vec![
            create(here, json!({ "at": "here" })),
            create(other_object, json!({ "at": "other object" })),
            create(other_workspace, json!({ "at": "other workspace" })),
        ],
    )
    .await;
    assert_eq!(row_count(&s).await, 3);
    apply(
        &s,
        vec![replace(
            here,
            json!({ "at": "here, changed" }),
            1,
            ReplaceKind::Updated,
        )],
    )
    .await;
    apply(
        &s,
        vec![Change::Remove {
            key: other_workspace,
            expect: 1,
        }],
    )
    .await;
    assert_eq!(
        row(&s, &here).await.unwrap()["data"],
        json!({ "at": "here, changed" })
    );
    let o = row(&s, &other_object).await.unwrap();
    assert_eq!(o["data"], json!({ "at": "other object" }));
    assert_eq!(o["rev"], json!(1));
    assert_eq!(row(&s, &other_workspace).await, None);
    assert_eq!(row_count(&s).await, 2);
}

// 10
async fn sequence() {
    let s = store().await;
    let a1 = apply(&s, vec![create(key(1, 2, 1), json!({}))]).await;
    let a2 = apply(
        &s,
        vec![
            create(key(1, 2, 2), json!({})),
            create(key(1, 2, 3), json!({})),
            create(key(1, 2, 4), json!({})),
        ],
    )
    .await;
    let a3 = apply(
        &s,
        vec![
            create(key(1, 2, 5), json!({})),
            create(key(1, 2, 6), json!({})),
        ],
    )
    .await;
    assert_eq!((a1.first_seq, a1.last_seq), (1, 1));
    assert_eq!((a2.first_seq, a2.last_seq), (2, 4));
    assert_eq!((a3.first_seq, a3.last_seq), (5, 6));

    let events = s.events_after(0, 100).await.unwrap();
    assert_eq!(
        events.iter().map(|e| e.seq).collect::<Vec<_>>(),
        (1..=6).collect::<Vec<_>>()
    );
    // In change order: event n is for record n.
    for e in &events {
        assert_eq!(e.key, key(1, 2, e.seq));
    }
    assert_eq!(events[1].batch, events[2].batch);
    assert_eq!(events[2].batch, events[3].batch);
    assert_eq!(events[4].batch, events[5].batch);
    assert_ne!(events[0].batch, events[1].batch);
    assert_ne!(events[1].batch, events[4].batch);
    assert_ne!(events[0].batch, events[4].batch);

    let page = s.events_after(2, 3).await.unwrap();
    assert_eq!(
        page.iter().map(|e| e.seq).collect::<Vec<_>>(),
        vec![3, 4, 5]
    );
    assert!(s.events_after(6, 10).await.unwrap().is_empty());
    assert_eq!(meta_seq(&s).await, 6);
}

// 11
async fn concurrency() {
    let s: Arc<dyn Store> = Arc::new(store().await);
    let tasks: Vec<_> = (1..=50u64)
        .map(|n| {
            let s = Arc::clone(&s);
            tokio::spawn(async move {
                s.apply(batch(vec![create(key(1, 2, n), json!({ "n": n }))]))
                    .await
            })
        })
        .collect();
    let mut seqs = Vec::new();
    for t in tasks {
        let applied = t.await.unwrap().unwrap();
        assert_eq!(applied.first_seq, applied.last_seq);
        seqs.push(applied.first_seq);
    }
    seqs.sort_unstable();
    assert_eq!(seqs, (1..=50).collect::<Vec<_>>());

    let events = s.events_after(0, 1000).await.unwrap();
    assert_eq!(
        events.iter().map(|e| e.seq).collect::<Vec<_>>(),
        (1..=50).collect::<Vec<_>>()
    );
    let mut keys: Vec<_> = events.iter().map(|e| e.key).collect();
    keys.sort();
    keys.dedup();
    assert_eq!(keys.len(), 50);
    assert_eq!(row_count(s.as_ref()).await, 50);
    assert_eq!(meta_seq(s.as_ref()).await, 50);
}

// 12
async fn large_batch() {
    let s = store().await;
    let changes: Vec<_> = (1..=1000u64)
        .map(|n| {
            create(
                key(1, 2, n),
                json!({ "n": n, "name": { "firstName": "x" } }),
            )
        })
        .collect();
    let applied = apply(&s, changes).await;
    assert_eq!(applied.revisions.len(), 1000);
    assert_eq!((applied.first_seq, applied.last_seq), (1, 1000));
    assert_eq!(row_count(&s).await, 1000);
    let events = s.events_after(0, 5000).await.unwrap();
    assert_eq!(events.len(), 1000);
    assert_eq!(events.last().unwrap().seq, 1000);
}

// 13
async fn invalid_batches() {
    let s = store().await;
    let k = key(1, 2, 3);
    let duplicate = batch(vec![create(k, json!({})), create(k, json!({}))]);
    let mut bad_at = batch(vec![create(key(1, 2, 4), json!({}))]);
    let expect_zero = batch(vec![replace(k, json!({}), 0, ReplaceKind::Updated)]);
    let remove_zero = batch(vec![Change::Remove { key: k, expect: 0 }]);
    let mut cases = vec![duplicate, expect_zero, remove_zero];
    for at in [
        "2026-11-18T09:30:00.000Z",
        "2026-11-18T09:30:00.000000",
        "2026-11-18 09:30:00.000000Z",
        "2026-11-18T09:30:00.000000+00:00",
        "2026-13-18T09:30:00.000000Z",
        "",
    ] {
        bad_at.at = at.to_string();
        cases.push(bad_at.clone());
    }
    for b in cases {
        let err = s.apply(b.clone()).await.unwrap_err();
        assert!(matches!(err, StoreError::Invalid(_)), "{b:?} gave {err:?}");
    }
    assert_eq!(row_count(&s).await, 0);
    assert_eq!(event_count(&s).await, 0);
    assert_eq!(meta_seq(&s).await, 0);
    // An empty batch is valid and writes nothing.
    let empty = apply(&s, vec![]).await;
    assert_eq!(
        empty,
        Applied {
            revisions: vec![],
            first_seq: 0,
            last_seq: 0
        }
    );
    assert_eq!(meta_seq(&s).await, 0);
}

// 14
async fn reopen() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("store");
    let k = key(1, 2, 3);
    let origin = {
        let s = StandaloneStore::open(&path, Options::default())
            .await
            .unwrap();
        apply(
            &s,
            vec![
                create(k, json!({ "n": 1 })),
                create(key(1, 2, 4), json!({})),
            ],
        )
        .await;
        apply(
            &s,
            vec![replace(k, json!({ "n": 2 }), 1, ReplaceKind::Updated)],
        )
        .await;
        s.origin().to_string()
    };
    // Let the dropped engine finish shutting down before the directory is
    // opened again.
    tokio::time::sleep(Duration::from_millis(200)).await;

    let s = StandaloneStore::open(&path, Options::default())
        .await
        .unwrap();
    assert_eq!(s.origin(), origin);
    assert_eq!(meta_seq(&s).await, 3);
    let r = row(&s, &k).await.unwrap();
    assert_eq!(r["data"], json!({ "n": 2 }));
    assert_eq!(r["rev"], json!(2));
    assert_eq!(row_count(&s).await, 2);
    let events = s.events_after(0, 100).await.unwrap();
    assert_eq!(
        events.iter().map(|e| e.seq).collect::<Vec<_>>(),
        vec![1, 2, 3]
    );
    assert!(events.iter().all(|e| e.origin == origin));
    let next = apply(&s, vec![Change::Remove { key: k, expect: 2 }]).await;
    assert_eq!((next.first_seq, next.last_seq), (4, 4));
}

// 15 = observation 8
async fn range() {
    let s = store().await;
    let (w, o) = (1, 2);
    // Inserted out of key order, with neighbours on every side: a smaller and
    // a larger object id in the same workspace, the same object id in
    // another workspace.
    let ids = [7u64, 3, 9, 1, 5];
    let mut changes: Vec<Change> = ids
        .iter()
        .map(|&i| create(key(w, o, i), json!({ "i": i })))
        .collect();
    for (ws, obj, i) in [
        (1, 1, 4),
        (1, 3, 2),
        (1, 20, 1),
        (2, 2, 1),
        (0, 2, 8),
        (1, 0, 6),
    ] {
        changes.push(create(key(ws, obj, i), json!({ "neighbour": true })));
    }
    apply(&s, changes).await;

    let (source, mut binds) = object_source(uuid(w), uuid(o));
    binds.insert("unused".into(), json!(null));
    let q = format!("SELECT {KEY_PROJECTION}, data FROM {source}");
    let out = s.read(&q, binds).await.unwrap();
    let got: Vec<String> = out[0]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["id"].as_str().unwrap().to_string())
        .collect();
    let mut want: Vec<String> = ids.iter().map(|&i| key(w, o, i).to_id()).collect();
    want.sort();
    assert_eq!(got, want, "exactly one object's rows, in key order");

    let (start, end) = object_range(uuid(w), uuid(o));
    assert!(got
        .iter()
        .all(|id| start.as_str() <= id.as_str() && id.as_str() < end.as_str()));
}

// 16, as the package words it: a malformed second statement gives
// `Statement { index: 1 }`. Cannot be met on SurrealDB 4.0.0: a syntax error
// fails the whole call before any statement runs, and the SDK reports a line
// and column, not a statement index. What does happen is asserted by
// `refused_statement_parse_error`; a statement refused while running gets its
// index (`refused_statement_at_run_time`).
#[test]
#[ignore = "SurrealDB 4.0.0 reports a parse error for the whole call, without a statement index"]
fn refused_statement() {
    run(async {
        let s = store().await;
        let err = s
            .read(
                "SELECT * FROM crm_record; SELECT * FROM crm_record WHERE (",
                Bindings::new(),
            )
            .await
            .unwrap_err();
        assert!(
            matches!(err, StoreError::Statement { index: 1, .. }),
            "{err:?}"
        );
    });
}

// 17
async fn timeout() {
    let s = StandaloneStore::in_memory(Options {
        query_timeout: Duration::from_millis(100),
    })
    .await
    .unwrap();
    let started = std::time::Instant::now();
    let err = s.read("SLEEP 500ms", Bindings::new()).await.unwrap_err();
    assert_eq!(err, StoreError::Timeout);
    assert!(started.elapsed() < Duration::from_millis(400));

    // Observed: abandoning the call at the timeout also abandons what was
    // left of it - the write after the SLEEP never becomes visible. The
    // control (same text, no timeout) shows the text does write. `read` is
    // confined to reads since WP-045, so this is shown on the SDK directly,
    // with the same client-side timeout.
    let raw = Surreal::new::<Mem>(()).await.unwrap();
    raw.use_ns("eck").use_db("crm").await.unwrap();
    raw.query("DEFINE TABLE crm_record SCHEMALESS")
        .await
        .unwrap()
        .check()
        .unwrap();
    let text = "SLEEP 300ms; CREATE type::record('crm_record', $id) CONTENT { rev: 1 }";
    let k = key(1, 2, 3);
    let abandoned = tokio::time::timeout(
        Duration::from_millis(100),
        raw.query(text).bind(("id", k.to_id())),
    )
    .await;
    assert!(abandoned.is_err(), "the call is abandoned at the timeout");
    tokio::time::sleep(Duration::from_millis(1000)).await;
    let rows = |db: Surreal<Db>| async move {
        let mut r = db.query("SELECT * FROM crm_record").await.unwrap();
        let rows: Vec<surrealdb::types::Value> = r.take(0).unwrap();
        rows.len()
    };
    assert_eq!(
        rows(raw.clone()).await,
        0,
        "not written, a second after the timeout"
    );
    let control = Surreal::new::<Mem>(()).await.unwrap();
    control.use_ns("eck").use_db("crm").await.unwrap();
    control
        .query("DEFINE TABLE crm_record SCHEMALESS")
        .await
        .unwrap()
        .check()
        .unwrap();
    control
        .query(text)
        .bind(("id", k.to_id()))
        .await
        .unwrap()
        .check()
        .unwrap();
    assert_eq!(rows(control).await, 1, "the control writes");
}

// 6 (the package's apply rule 6): a failure of the database in mid-batch
// leaves neither rows nor events. The failure is staged by planting the id
// of the batch's second event before the batch runs.
async fn database_failure_mid_batch() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("store");
    let origin = {
        let s = StandaloneStore::open(&path, Options::default())
            .await
            .unwrap();
        apply(&s, vec![create(key(1, 2, 1), json!({}))]).await;
        s.origin().to_string()
    };
    tokio::time::sleep(Duration::from_millis(300)).await;
    {
        // Planted around the store: `read` cannot write.
        let planted = format!("{origin}/{:020}", 3);
        let raw = raw_kv(&path).await;
        raw.query(
            "CREATE type::record('crm_event', $id) CONTENT { origin: 'planted', seq: 0, batch: '', \
             workspace: '', object: '', rid: '', kind: 'created', before: null, after: null, \
             actor: null, at: '' }",
        )
        .bind(("id", planted))
        .await
        .unwrap()
        .check()
        .unwrap();
    }
    tokio::time::sleep(Duration::from_millis(300)).await;
    let s = StandaloneStore::open(&path, Options::default())
        .await
        .unwrap();
    let err = s
        .apply(batch(vec![
            create(key(1, 2, 2), json!({})),
            create(key(1, 2, 3), json!({})),
            replace(key(1, 2, 1), json!({ "n": 1 }), 1, ReplaceKind::Updated),
        ]))
        .await
        .unwrap_err();
    assert!(matches!(err, StoreError::Unavailable(_)), "{err:?}");
    assert_eq!(row_count(&s).await, 1);
    assert_eq!(row(&s, &key(1, 2, 1)).await.unwrap()["rev"], json!(1));
    assert_eq!(
        event_count(&s).await,
        2,
        "the first event and the planted one"
    );
    assert_eq!(meta_seq(&s).await, 1);
}

// WP-045: `read` runs in a read-only transaction. A write - alone, or hidden
// in a later statement - is refused by the database as that statement's
// error, and nothing is written.
async fn read_refuses_writes() {
    let s = store().await;
    let k = key(1, 2, 3);
    apply(&s, vec![create(k, json!({ "n": 1 }))]).await;
    let events_before = event_count(&s).await;

    let err = s
        .read(
            "CREATE type::record('crm_record', $id) CONTENT { workspace: '', object: '', rid: '', data: {}, rev: 1 }",
            bindings(json!({ "id": key(1, 2, 4).to_id() })),
        )
        .await
        .unwrap_err();
    assert!(
        matches!(err, StoreError::Statement { index: 0, .. }),
        "{err:?}"
    );
    assert_eq!(row_count(&s).await, 1, "no row was created");

    let err = s
        .read(
            "SELECT * FROM crm_record; DELETE type::record('crm_record', $id)",
            bindings(json!({ "id": k.to_id() })),
        )
        .await
        .unwrap_err();
    assert!(
        matches!(err, StoreError::Statement { index: 1, .. }),
        "{err:?}"
    );
    assert!(row(&s, &k).await.is_some(), "the delete did not happen");
    assert_eq!(row(&s, &k).await.unwrap()["rev"], json!(1));

    // DDL too, and a write in a subquery; then the store still reads and
    // writes.
    for q in [
        "DEFINE TABLE t2",
        "SELECT *, (DELETE crm_record) AS gone FROM crm_record",
    ] {
        let err = s.read(q, Bindings::new()).await.unwrap_err();
        assert!(matches!(err, StoreError::Statement { .. }), "{q}: {err:?}");
    }
    assert_eq!(row_count(&s).await, 1);
    assert_eq!(event_count(&s).await, events_before);
    apply(&s, vec![create(key(1, 2, 5), json!({}))]).await;
    assert_eq!(row_count(&s).await, 2);
}

// WP-045: every read opens its own read-only transaction on its own session;
// reads and write batches running at the same time see committed state.
async fn read_sees_committed_writes_and_concurrent_reads() {
    let s = Arc::new(store().await);
    let mut tasks = Vec::new();
    for n in 0..8u64 {
        let s = Arc::clone(&s);
        tasks.push(tokio::spawn(async move {
            apply(
                s.as_ref(),
                vec![create(key(1, 2, n + 1), json!({ "n": n }))],
            )
            .await;
            // The writer's own commit is visible to the next read.
            assert!(row_count(s.as_ref()).await >= 1);
        }));
    }
    for t in tasks {
        t.await.unwrap();
    }
    assert_eq!(row_count(s.as_ref()).await, 8);
}

// ---- 18: observations 1-7. Each asserts what SurrealDB 4.0.0 was SEEN to
// do (eck/docs/notes/surrealdb-4-observed.md), not what we would like.

/// Rows for the ordering and comparison observations: `data.f` is a string,
/// `null`, or absent (`i` 99).
async fn ordering_store() -> StandaloneStore {
    let s = store().await;
    let values = [
        json!("b"),
        json!(null),
        json!("a"),
        json!("B"),
        json!(null),
        json!("é"),
        json!("z"),
        json!(""),
        json!("10"),
        json!("9"),
    ];
    let mut changes: Vec<Change> = values
        .iter()
        .enumerate()
        .map(|(i, v)| create(key(1, 2, i as u64 + 10), json!({ "f": v, "i": i })))
        .collect();
    changes.push(create(key(1, 2, 99), json!({ "i": 99 })));
    apply(&s, changes).await;
    s
}

/// The rows of a one-statement read.
async fn column(s: &dyn Store, q: &str, b: Value) -> Vec<Value> {
    s.read(q, bindings(b)).await.unwrap()[0]
        .as_array()
        .unwrap()
        .clone()
}

// Observation 1
async fn observed_null_and_absent() {
    let s = store().await;
    let k = key(1, 2, 3);
    apply(&s, vec![create(k, json!({ "n": null, "s": "x" }))]).await;
    // A null inside `data` survives the round trip as null; the key stays.
    assert_eq!(
        row(&s, &k).await.unwrap()["data"],
        json!({ "n": null, "s": "x" })
    );

    let id = json!({ "id": k.to_id() });
    // Projected, an absent path and a null one both arrive as JSON null, and
    // the absent one is NOT left out of the result object.
    let projected = column(
        &s,
        "SELECT data.n AS n, data.never AS never FROM type::record('crm_record', $id)",
        id.clone(),
    )
    .await;
    assert_eq!(projected, vec![json!({ "n": null, "never": null })]);
    // Inside the database they differ: absent is NONE, null is NULL, and
    // neither equals the other.
    let tests = column(
        &s,
        "SELECT VALUE { n_type: type::of(data.n), never_type: type::of(data.never), \
         n_is_null: data.n = NULL, n_is_none: data.n = NONE, \
         never_is_null: data.never = NULL, never_is_none: data.never = NONE } \
         FROM type::record('crm_record', $id)",
        id,
    )
    .await;
    assert_eq!(
        tests,
        vec![json!({
            "n_type": "null", "never_type": "none",
            "n_is_null": true, "n_is_none": false,
            "never_is_null": false, "never_is_none": true
        })]
    );
    // A JSON null binding is NULL: it matches the null field, not the absent one.
    let q = "SELECT VALUE record::id(id) FROM crm_record WHERE data.n = $x";
    assert_eq!(column(&s, q, json!({ "x": null })).await.len(), 1);
    let q = "SELECT VALUE record::id(id) FROM crm_record WHERE data.never = $x";
    assert_eq!(column(&s, q, json!({ "x": null })).await.len(), 0);
}

// Observation 2
async fn observed_key_order() {
    let back = round_trip(json!({ "z": 1, "a": 2, "m": { "y": 1, "b": 2 } })).await;
    // Equal as maps either way; the ORDER is what is observed: sorted by key,
    // at every level, not the order written.
    let keys: Vec<&String> = back.as_object().unwrap().keys().collect();
    assert_eq!(keys, ["a", "m", "z"]);
    let inner: Vec<&String> = back["m"].as_object().unwrap().keys().collect();
    assert_eq!(inner, ["b", "y"]);
}

// Observation 3
async fn observed_numbers() {
    let written = "[0, 1, -1, 1.0, 2.5, 1e21, 9007199254740993, 0.1, -0.0, 18446744073709551615]";
    let back = round_trip(serde_json::from_str(written).unwrap()).await;
    assert_eq!(
        serde_json::to_string(&back).unwrap(),
        r#"[0,1,-1,1.0,2.5,1e+21,9007199254740993,0.1,-0.0,"18446744073709551615"]"#
    );
    // What the database holds them as.
    let s = store().await;
    let k = key(1, 2, 3);
    let value: Value = serde_json::from_str(written).unwrap();
    apply(&s, vec![create(k, json!({ "v": value }))]).await;
    let types = column(
        &s,
        "SELECT VALUE data.v.map(|$x| type::of($x)) FROM type::record('crm_record', $id)",
        json!({ "id": k.to_id() }),
    )
    .await;
    assert_eq!(
        types,
        vec![json!([
            "int", "int", "int", "float", "float", "float", "int", "float", "float", "decimal"
        ])]
    );
}

// Observation 4
async fn observed_strings() {
    let big = "x".repeat(1024 * 1024);
    let strings = vec![
        json!("2026-11-18T09:30:00.000Z"),
        json!("person:abc"),
        json!("20202020-0000-4000-8000-000000000001"),
        json!("1"),
        json!(""),
        json!("a`b"),
        json!("a⟩b"),
        json!("a\u{7}b"),
        json!("true"),
        json!("null"),
        json!("NONE"),
        json!("d'2026-11-18'"),
        json!(big),
    ];
    let back = round_trip(Value::Array(strings.clone())).await;
    assert_eq!(back, Value::Array(strings));
    // As bindings, inside the database, they are strings too.
    let s = store().await;
    let out = s
        .read(
            "RETURN [type::of($a), type::of($b), type::of($c), string::len($d)]",
            bindings(json!({
                "a": "2026-11-18T09:30:00.000Z", "b": "person:abc",
                "c": "20202020-0000-4000-8000-000000000001", "d": big
            })),
        )
        .await
        .unwrap();
    assert_eq!(
        out,
        vec![json!(["string", "string", "string", 1024 * 1024])]
    );
}

// Observation 5
async fn observed_empty_containers() {
    let back = round_trip(json!({ "list": [], "object": {}, "nested": { "list": [] } })).await;
    assert_eq!(
        back,
        json!({ "list": [], "object": {}, "nested": { "list": [] } })
    );
}

/// The `i` of each row a read returned, in order.
async fn order_of(s: &dyn Store, q: &str) -> Vec<u64> {
    column(s, q, json!({}))
        .await
        .into_iter()
        .map(|r| r["i"].as_u64().unwrap())
        .collect()
}

// Observation 6
async fn observed_order_by_null() {
    let s = ordering_store().await;
    // Ascending: absent (NONE) first, then the nulls, then the strings in
    // code-point order. Descending is the exact reverse: absent last.
    let asc = order_of(
        &s,
        "SELECT data.f AS f, data.i AS i FROM crm_record ORDER BY f ASC",
    )
    .await;
    assert_eq!(asc, vec![99, 1, 4, 7, 8, 9, 3, 2, 0, 6, 5]);
    let desc = order_of(
        &s,
        "SELECT data.f AS f, data.i AS i FROM crm_record ORDER BY f DESC",
    )
    .await;
    assert_eq!(desc, vec![5, 6, 0, 2, 3, 9, 8, 7, 1, 4, 99]);
    // ORDER BY a path that is NOT in the projection is accepted by 4.0.0 and
    // sorts the same way.
    let unprojected = order_of(&s, "SELECT data.i AS i FROM crm_record ORDER BY data.f ASC").await;
    assert_eq!(unprojected, asc);
}

// Observation 7
async fn observed_string_comparison() {
    let s = ordering_store().await;
    let out = s
        .read(
            "RETURN [$upper_b < $lower_a, $e_acute < $z, '10' < '9', $null < $lower_a]",
            bindings(
                json!({ "upper_b": "B", "lower_a": "a", "e_acute": "é", "z": "z", "null": null }),
            ),
        )
        .await
        .unwrap();
    // Code-point (= UTF-8 byte) order, no collation: "B" < "a", "é" > "z",
    // "10" < "9"; and null is below every string.
    assert_eq!(out, vec![json!([true, false, true, true])]);
    // Against a field: `< 'a'` also matches the null AND the absent field.
    let below = column(
        &s,
        "SELECT VALUE data.i FROM crm_record WHERE data.f < $x ORDER BY data.f",
        json!({ "x": "a" }),
    )
    .await;
    assert_eq!(below, [99, 1, 4, 7, 8, 9, 3].map(|i| json!(i)).to_vec());
    let above = column(
        &s,
        "SELECT VALUE data.f FROM crm_record WHERE data.f > $x",
        json!({ "x": "z" }),
    )
    .await;
    assert_eq!(above, vec![json!("é")]);
}

// A statement that fails only when it runs (here: an undefined table) is
// refused with its own index.
async fn refused_statement_at_run_time() {
    let s = store().await;
    let err = s
        .read(
            "SELECT * FROM crm_record; SELECT * FROM no_such_table",
            Bindings::new(),
        )
        .await
        .unwrap_err();
    assert!(
        matches!(err, StoreError::Statement { index: 1, .. }),
        "{err:?}"
    );
}

// A syntactically malformed statement fails the whole call before any
// statement runs: the SDK reports a parse error with a line and column, not
// a statement index. The store reports it as `Statement { index: 0 }` with
// the parser's message (see the observations file).
async fn refused_statement_parse_error() {
    let s = store().await;
    let err = s
        .read(
            "SELECT * FROM crm_record; SELECT * FROM crm_record WHERE (",
            Bindings::new(),
        )
        .await
        .unwrap_err();
    let StoreError::Statement { index, message } = err else {
        panic!("expected Statement, got {err:?}")
    };
    assert_eq!(index, 0);
    assert!(message.contains("Parse error"), "{message}");
}

// Opening: a store written by a newer schema is refused.
async fn newer_schema_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("store");
    {
        StandaloneStore::open(&path, Options::default())
            .await
            .unwrap();
    }
    tokio::time::sleep(Duration::from_millis(200)).await;
    {
        // Around the store: `read` cannot write.
        let raw = raw_kv(&path).await;
        raw.query("UPDATE crm_meta:store SET schema = 2")
            .await
            .unwrap()
            .check()
            .unwrap();
    }
    tokio::time::sleep(Duration::from_millis(200)).await;
    let err = StandaloneStore::open(&path, Options::default())
        .await
        .unwrap_err();
    assert!(matches!(err, StoreError::Unavailable(_)), "{err:?}");
}

tests!(
    create_and_read_back,
    replace_row,
    remove,
    create_twice,
    stale_revision,
    missing,
    all_or_nothing,
    every_conflict_is_reported,
    same_id_elsewhere,
    sequence,
    concurrency,
    large_batch,
    invalid_batches,
    reopen,
    range,
    timeout,
    database_failure_mid_batch,
    read_refuses_writes,
    read_sees_committed_writes_and_concurrent_reads,
    newer_schema_is_refused,
    observed_null_and_absent,
    observed_key_order,
    observed_numbers,
    observed_strings,
    observed_empty_containers,
    observed_order_by_null,
    observed_string_comparison,
    refused_statement_at_run_time,
    refused_statement_parse_error,
);
