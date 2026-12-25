//! The time of `search` by the number of records in its scope (WP-074): `cargo run --release -p crm-exec --example search_bench -- <dir>
//! <answer.json> <rows> [runs]`. `<dir>` is a disposable copy of an import (`store/`, `definitions.json`), which is filled up to `<rows>` records of the
//! searched objects with copies of its own records; `<answer.json>` holds the `data` of `SearchDefinitions::QUERY`. Prints p50 and p95 in
//! milliseconds, of one search at a time and of five at once. Permissions are off: they cost the same for every number of rows.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use crm_core::classify::{
    classify, parse, Classification, ClassifyOptions, DEFAULT_MAX_ROOT_FIELDS,
};
use crm_core::metadata::{workspace_from_api_json, WorkspaceMetadata};
use crm_core::order::TextOrder;
use crm_exec::{Executor, Options, SearchDefinitions};
use crm_store::{
    object_source, Change, Options as StoreOptions, RecordKey, StandaloneStore, Store, WriteBatch,
};
use serde_json::{json, Map, Value};
use uuid::Uuid;

const SEARCHED: [&str; 5] = ["person", "company", "opportunity", "note", "task"];
/// From one letter that starts a word of most records to words nobody has.
const INPUTS: [&str; 12] = [
    "s",
    "a",
    "smith",
    "note",
    "ronald smith",
    "jane austen apple",
    "@apple.dev",
    "+33",
    "follow up call",
    "google.com",
    "nosuchword",
    "東京",
];
const QUERY: &str = "query Search($searchInput: String!, $limit: Int!, $named: [String!]) { search(searchInput: $searchInput, limit: $limit, includedObjectNameSingulars: $named) { edges { node { recordId objectNameSingular objectLabelSingular label imageUrl tsRankCD tsRank } cursor } pageInfo { hasNextPage endCursor } } }";

struct Bench {
    store: StandaloneStore,
    workspace: WorkspaceMetadata,
    options: Options,
    definitions: SearchDefinitions,
}

fn main() {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let [dir, answer, rows, rest @ ..] = arguments.as_slice() else {
        panic!("usage: search_bench <dir> <answer.json> <rows> [runs]");
    };
    let (dir, answer) = (PathBuf::from(dir), PathBuf::from(answer));
    let rows: usize = rows.parse().expect("a number of rows");
    let runs: usize = rest
        .first()
        .map_or(10, |runs| runs.parse().expect("a number of runs"));
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .thread_stack_size(10 * 1024 * 1024)
        .enable_all()
        .build()
        .unwrap();
    runtime.block_on(async move {
        tokio::spawn(bench(dir, answer, rows, runs)).await.unwrap();
    });
}

async fn bench(dir: PathBuf, answer: PathBuf, rows: usize, runs: usize) {
    let read = |path: PathBuf| -> Value {
        serde_json::from_slice(&std::fs::read(path).expect("the file reads")).expect("json")
    };
    let workspace =
        workspace_from_api_json(&read(dir.join("definitions.json"))).expect("the definitions");
    let answer = read(answer);
    let definitions = SearchDefinitions::from_answer(answer.get("data").unwrap_or(&answer))
        .expect("the search definitions");
    let store = StandaloneStore::open_existing(
        &dir.join("store"),
        StoreOptions {
            query_timeout: Duration::from_secs(120),
        },
    )
    .await
    .expect("the store opens");
    let options = Options {
        served: workspace.objects().iter().map(|object| object.id).collect(),
        text_order: TextOrder::CodePoint,
        withheld: Default::default(),
        viewer_scoped: Default::default(),
        text_scan_max: crm_exec::TEXT_ORDER_SCAN_MAX,
        search_scan_max: u64::MAX - 1,
        group_by_bytes_max: crm_exec::GROUP_BY_BYTES_MAX,
    };
    let bench: &'static Bench = Box::leak(Box::new(Bench {
        store,
        workspace,
        options,
        definitions,
    }));
    let started = Instant::now();
    let held = fill(bench, rows).await;
    println!("{held} records in scope, filled in {:?}", started.elapsed());

    one(bench, "warm-up").await;
    let mut single = Vec::new();
    for input in INPUTS {
        let mut times = Vec::new();
        for _ in 0..runs {
            times.push(one(bench, input).await);
        }
        report(&format!("{input:?}"), &mut times);
        single.append(&mut times);
    }
    report("one at a time", &mut single);
    println!("memory at its highest: {}", highest_memory());
    let mut five = Vec::new();
    let started = Instant::now();
    for round in 0..runs * INPUTS.len() / 5 {
        let tasks: Vec<_> = (0..5)
            .map(|n| tokio::spawn(one(bench, INPUTS[(round * 5 + n) % INPUTS.len()])))
            .collect();
        for task in tasks {
            five.push(task.await.unwrap());
        }
    }
    let each = started.elapsed().as_secs_f64() / five.len() as f64;
    report("five at once", &mut five);
    println!("five at once: {:.1} searches a second", 1.0 / each);
    println!("memory at its highest: {}", highest_memory());
}

fn highest_memory() -> String {
    std::fs::read_to_string("/proc/self/status")
        .ok()
        .and_then(|status| {
            let line = status.lines().find(|line| line.starts_with("VmHWM:"))?;
            Some(line["VmHWM:".len()..].trim().to_owned())
        })
        .unwrap_or_else(|| "not known".into())
}

fn report(name: &str, times: &mut [f64]) {
    times.sort_by(f64::total_cmp);
    let at = |share: f64| times[((times.len() as f64 * share) as usize).min(times.len() - 1)];
    println!(
        "{name}: p50 {:.1} ms, p95 {:.1} ms, max {:.1} ms ({} searches)",
        at(0.5),
        at(0.95),
        at(1.0),
        times.len()
    );
}

async fn one(bench: &'static Bench, input: &'static str) -> f64 {
    let started = Instant::now();
    let document = parse(QUERY).expect("parses");
    let options = ClassifyOptions {
        max_root_fields: DEFAULT_MAX_ROOT_FIELDS,
        record_derived_static_fields: &["search"],
    };
    let Classification::RecordDerived(request) =
        classify(&document, None, &bench.workspace, &options)
    else {
        panic!("not a search");
    };
    let variables = json!({ "searchInput": input, "limit": 30, "named": SEARCHED });
    let executor = Executor {
        store: &bench.store,
        workspace: &bench.workspace,
        options: &bench.options,
        gate: None,
    };
    let none = Map::new();
    let variables = variables.as_object().unwrap_or(&none);
    executor
        .execute_search(&bench.definitions, &request, &document, variables)
        .await
        .expect("served");
    started.elapsed().as_secs_f64() * 1000.0
}

/// Copies the records of the searched objects under new ids, in turn, until there are `rows` of them.
async fn fill(bench: &Bench, rows: usize) -> usize {
    let mut own: Vec<(Uuid, Vec<Value>)> = Vec::new();
    for name in SEARCHED {
        let object = (bench.workspace.objects().iter())
            .find(|object| object.name_singular == name)
            .expect("a searched object");
        let (source, bindings) = object_source(object.id);
        let statement = format!("SELECT VALUE data FROM {source};");
        let result = bench.store.read(&statement, bindings).await;
        let result = result.expect("the records read");
        own.push((object.id, result[0].as_array().expect("rows").clone()));
    }
    let mut held: usize = own.iter().map(|(_, records)| records.len()).sum();
    let found = held;
    let mut next = 0usize;
    while held < rows {
        let mut changes = Vec::new();
        while changes.len() < 1000 && held + changes.len() < rows {
            let mut index = next % found;
            next += 1;
            let mut object = own.iter();
            let (object, record) = loop {
                let (id, records) = object.next().expect("an index below the total");
                match records.get(index) {
                    Some(record) => break (*id, record),
                    None => index -= records.len(),
                }
            };
            let id = Uuid::from_u128(0x7e57_0000_0000_4000_8000_0000_0000_0000 + next as u128);
            let mut data = record.as_object().expect("a document").clone();
            data.insert("id".into(), json!(id.to_string()));
            let key = RecordKey {
                workspace: bench.workspace.workspace_id(),
                object,
                id,
            };
            changes.push(Change::Create { key, data });
        }
        held += changes.len();
        let batch = WriteBatch {
            at: "2026-12-25T00:00:00.000000Z".into(),
            actor: json!({ "bench": true }),
            changes,
        };
        bench.store.apply(batch).await.expect("the copies apply");
    }
    held
}
