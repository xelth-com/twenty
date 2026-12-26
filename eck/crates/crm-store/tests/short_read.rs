//! A whole-range read beside others returns every row (the read-ahead of surrealdb-core 4.0.1 lost the rest of a range without an error).

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use surrealdb::engine::local::{Db, SurrealKv};
use surrealdb::types::Value;
use surrealdb::Surreal;

const ROWS: usize = 4000;

/// The engine reads ahead while at most half as many scans are open as there are cores: these open and close all the time and
/// cross that line. The fault shows itself with 3 cores; with 8 the published engine passes too, so give the test 3 (`taskset`).
fn small_readers() -> usize {
    std::thread::available_parallelism().map_or(1, |cores| cores.get()) + 3
}

async fn rows_of(db: &Surreal<Db>, query: &str) -> usize {
    let mut answer = db.query(query).await.expect("the query runs");
    match answer.take::<Value>(0).expect("the statement answers") {
        Value::Array(rows) => rows.len(),
        other => panic!("not a list: {other:?}"),
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_whole_range_read_beside_others_returns_every_row() {
    let dir = tempfile::tempdir().expect("a directory");
    let db = Surreal::new::<SurrealKv>(dir.path().join("store"))
        .await
        .expect("the engine opens");
    db.use_ns("t").use_db("t").await.expect("a database");
    db.query(format!(
        "DEFINE TABLE row SCHEMALESS; DEFINE TABLE small SCHEMALESS; \
         FOR $i IN 0..{ROWS} {{ CREATE type::record('row', $i) SET n = $i, text = 'a row of some length to fill a page' }}; \
         FOR $i IN 0..5 {{ CREATE type::record('small', $i) SET n = $i }}"
    ))
    .await
    .expect("the rows are written")
    .check()
    .expect("no statement fails");
    let seconds = std::env::var("ECK_SHORT_READ_SECONDS")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(20);

    let done = Arc::new(AtomicBool::new(false));
    let small = Arc::new(AtomicUsize::new(0));
    let mut others = Vec::new();
    for _ in 0..small_readers() {
        let (db, done, small) = (db.clone(), Arc::clone(&done), Arc::clone(&small));
        others.push(tokio::spawn(async move {
            while !done.load(Ordering::Relaxed) {
                assert_eq!(rows_of(&db, "SELECT n FROM small").await, 5);
                small.fetch_add(1, Ordering::Relaxed);
            }
        }));
    }
    let (mut asked, mut short) = (0, Vec::new());
    let end = Instant::now() + Duration::from_secs(seconds);
    while Instant::now() < end {
        for query in [
            "SELECT n, text FROM row ORDER BY n",
            "SELECT VALUE n FROM row",
        ] {
            asked += 1;
            let held = rows_of(&db, query).await;
            if held != ROWS {
                short.push((held, query));
            }
        }
    }
    done.store(true, Ordering::Relaxed);
    for other in others {
        other.await.expect("a small reader ends");
    }
    println!(
        "{asked} whole reads beside {} small ones, {} short {:?}",
        small.load(Ordering::Relaxed),
        short.len(),
        &short[..short.len().min(8)]
    );
    assert!(
        short.is_empty(),
        "{} of {asked} reads came back short",
        short.len()
    );
}
