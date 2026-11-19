//! WP-046: layout D (a table per object) and the index sweep.
//!
//! - `generate --layout per`: the same data set as the one table, loaded into
//!   one table per object by the bulk path (no events);
//! - `run` on a layout-D directory: the queries of WP-043 without and with
//!   layout D's indexes;
//! - `small`: a scan-and-sort first page on objects of 1,000 to 20,000
//!   records (either layout);
//! - `sweep`: one create, one replace and a batch of 60 creates on `person`
//!   with 0, 7, 20 and 50 indexes, the size on disk, a create on a small
//!   other object, each right after the build and again after an idle period.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use crm_store::{Data, RecordKey};
use serde_json::{json, Value};

use crate::bench::{measure_small_create, measure_writes, Bench};
use crate::generate::{
    self, all_rows, dir_size, object, scale_rows, sweep_person, table_of, LOAD_BATCH,
    OBJECTS_SCALE, OBJ_COMPANY, OBJ_OTHER_BASE, OBJ_PERSON, OBJ_PERSON_W2, OTHER_OBJECTS,
    SCALE_SIZES,
};
use crate::perobject::PerStore;
use crate::queries::{
    self, define_statement, remove_statement, sweep_indexes, Ctx, Variant, INDEXES_C, INDEXES_D,
    INDEX_B,
};
use crate::run::{exec, Run};
use crate::{block_on, flag, has, open_store, store_dir, STORE_TIMEOUT};

pub async fn open_per(dir: &Path) -> Result<PerStore, String> {
    PerStore::open(&store_dir(dir), STORE_TIMEOUT)
        .await
        .map_err(|e| format!("cannot open the layout-D store in {}: {e}", dir.display()))
}

/// The layout of a generated directory: `"one"` or `"per"`.
pub fn layout_of(dir: &Path) -> Option<(String, Value)> {
    let load: Value = std::fs::read_to_string(dir.join("load.json"))
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())?;
    let layout = load["layout"].as_str().unwrap_or("one").to_string();
    Some((layout, load))
}

/// Free space, in GiB, of the disk holding `path` (`df`, which the shell
/// environment of the benchmark has). `None` if it cannot be told.
pub fn free_gib(path: &Path) -> Option<f64> {
    let out = std::process::Command::new("df")
        .arg("-k")
        .arg(path)
        .output()
        .ok()?;
    let text = String::from_utf8_lossy(&out.stdout).into_owned();
    let line = text.lines().nth(1)?;
    let avail: f64 = line.split_whitespace().nth(3)?.parse().ok()?;
    Some(avail / (1024.0 * 1024.0))
}

// ---- generate ------------------------------------------------------------

/// `generate --layout per`: the bulk load of layout D.
pub async fn generate_per(people: usize, dir: &Path, batch_size: usize) -> Result<Value, String> {
    let store = open_per(dir).await?;
    let mut tables = vec![
        object(OBJ_PERSON),
        object(OBJ_COMPANY),
        object(OBJ_PERSON_W2),
    ];
    for o in 0..OTHER_OBJECTS {
        tables.push(object(OBJ_OTHER_BASE + o as u32));
    }
    for t in &tables {
        store
            .create_table(&table_of(*t))
            .await
            .map_err(|e| e.to_string())?;
    }
    eprintln!(
        "loading {people} people into {} tables by INSERT, {batch_size} rows per statement; no events",
        tables.len()
    );
    let started = Instant::now();
    let mut rows = 0u64;
    let mut batch: Vec<(RecordKey, Data)> = Vec::with_capacity(batch_size);
    let mut batches = 0u64;
    let mut current: Option<uuid::Uuid> = None;
    for (key, data) in all_rows(people) {
        if current.is_some_and(|c| c != key.object) || batch.len() >= batch_size {
            flush(&store, &mut batch, &mut rows).await?;
            batches += 1;
            if batches.is_multiple_of(100) {
                eprintln!(
                    "  {rows} rows, {:.0} s, {:.0} rows/s",
                    started.elapsed().as_secs_f64(),
                    rows as f64 / started.elapsed().as_secs_f64()
                );
            }
        }
        current = Some(key.object);
        batch.push((key, data));
    }
    flush(&store, &mut batch, &mut rows).await?;
    let seconds = started.elapsed().as_secs_f64();
    drop(store);
    Ok(json!({
        "layout": "per",
        "people": people,
        "rows": rows,
        "seconds": seconds,
        "rows_per_second": rows as f64 / seconds,
        "bytes_on_disk": dir_size(&store_dir(dir)),
        "batch_size": batch_size,
        "events": false,
    }))
}

async fn flush(
    store: &PerStore,
    batch: &mut Vec<(RecordKey, Data)>,
    rows: &mut u64,
) -> Result<(), String> {
    let Some((first, _)) = batch.first() else {
        return Ok(());
    };
    let table = table_of(first.object);
    *rows += batch.len() as u64;
    store
        .insert_rows(&table, batch)
        .await
        .map_err(|e| format!("insert into {table} failed: {e}"))?;
    batch.clear();
    Ok(())
}

// ---- run (layout D) ------------------------------------------------------

pub fn cmd_run_per(args: &[String], dir: &Path, load: Value) -> i32 {
    let out = flag(args, "--out")
        .map(PathBuf::from)
        .unwrap_or_else(|| dir.join("results.json"));
    let runs = flag(args, "--runs")
        .and_then(|s| s.parse().ok())
        .unwrap_or(200usize);
    let warmup = flag(args, "--warmup")
        .and_then(|s| s.parse().ok())
        .unwrap_or(20usize);
    let resume = has(args, "--resume");
    let dir = dir.to_path_buf();
    let result = block_on(async move { run_per(&dir, &out, runs, warmup, resume, load).await });
    match result {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("{e}");
            1
        }
    }
}

async fn run_per(
    dir: &Path,
    out: &Path,
    runs: usize,
    warmup: usize,
    resume: bool,
    load: Value,
) -> Result<(), String> {
    let people = load["people"].as_u64().ok_or("load.json has no people")? as usize;
    eprintln!("building the query context for {people} people");
    let ctx = Ctx::new(people);
    let store = open_per(dir).await?;
    let table = table_of(object(OBJ_PERSON));
    let mut run = Run::start(
        out,
        json!({
            "layout": "per",
            "people": people,
            "release": !cfg!(debug_assertions),
            "load": load,
            "largest_company_people": ctx.largest_company_people,
            "small_companies": ctx.small_companies.len(),
            "measurements": [],
            "indexes": [],
            "writes": [],
            "sizes": [],
        }),
        resume,
        runs,
        warmup,
    );
    let wanted = |_: &str| true;
    if !resume {
        for ix in INDEXES_D {
            exec(&store, &remove_statement(&table, ix.name)).await?;
        }
    }
    run.record_size(dir, "start");

    // ---- D: no index -----------------------------------------------------
    run.reads(&store, &ctx, Variant::D, &wanted).await?;
    run.second_workspace(&store, Variant::D).await?;
    run.writes_with(&store, "no index", sweep_person, true)
        .await?;
    run.writes_with(&store, "no index, no events", sweep_person, false)
        .await?;

    // ---- D with its indexes ----------------------------------------------
    for ix in INDEXES_D {
        run.define(&store, dir, &table, ix).await?;
    }
    run.writes_with(
        &store,
        "indexes, right after the builds",
        sweep_person,
        true,
    )
    .await?;
    run.reads(&store, &ctx, Variant::DIx, &wanted).await?;
    run.reads(&store, &ctx, Variant::DHint, &wanted).await?;
    run.second_workspace(&store, Variant::DIx).await?;
    run.writes_with(&store, "indexes, repeated", sweep_person, true)
        .await?;
    run.writes_with(&store, "indexes, repeated, no events", sweep_person, false)
        .await?;
    run.record_size(dir, "end");
    eprintln!("done; results in {}", out.display());
    Ok(())
}

// ---- small objects ---------------------------------------------------------

pub fn cmd_small(args: &[String]) -> i32 {
    let Some(dir) = flag(args, "--dir") else {
        eprintln!("small needs --dir");
        return 2;
    };
    let dir = PathBuf::from(dir);
    let out = flag(args, "--out")
        .map(PathBuf::from)
        .unwrap_or_else(|| dir.join("small.json"));
    let result = block_on(async move { small(&dir, &out).await });
    match result {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("{e}");
            1
        }
    }
}

/// Adds the size-test objects to the store and measures query 1's shape on
/// each: a scan and sort of the whole object, 200 runs, no index.
async fn small(dir: &Path, out: &Path) -> Result<(), String> {
    let (layout, load) = layout_of(dir).ok_or("no load.json: run `generate` first")?;
    let per = layout == "per";
    let store: Box<dyn Bench> = if per {
        Box::new(open_per(dir).await?)
    } else {
        Box::new(open_store(dir).await?)
    };
    let mut run = Run::start(
        out,
        json!({
            "layout": layout,
            "people": load["people"],
            "release": !cfg!(debug_assertions),
            "load": load,
            "measurements": [],
            "indexes": [],
            "writes": [],
            "sizes": [],
        }),
        false,
        200,
        20,
    );
    if per {
        for n in 0..OBJECTS_SCALE {
            let table = table_of(object(generate::OBJ_SCALE_BASE + n as u32));
            store
                .ddl(&format!(
                    "DEFINE TABLE IF NOT EXISTS {table} SCHEMAFULL;
                 DEFINE FIELD IF NOT EXISTS data ON {table} TYPE object FLEXIBLE;
                 DEFINE FIELD IF NOT EXISTS rev ON {table} TYPE int;"
                ))
                .await?;
        }
    }
    for (n, size) in SCALE_SIZES.iter().copied().enumerate() {
        let rows: Vec<(RecordKey, Data)> = scale_rows(n).collect();
        for chunk in rows.chunks(LOAD_BATCH) {
            store.create(chunk.to_vec(), false).await?;
        }
        eprintln!("object of {size} records loaded");
    }
    let variant = if per { Variant::D } else { Variant::A };
    for (n, size) in SCALE_SIZES.iter().copied().enumerate() {
        let make = |_run: usize| queries::scale_first_page(n as u32, variant);
        let mut entry = run.measure(store.as_ref(), &make).await;
        let key = format!("S{size}/{}", variant.name());
        entry["key"] = json!(key);
        entry["query"] = json!(format!("S{size}"));
        entry["title"] = json!(format!(
            "first page by position (scan and sort) of an object of {size} records"
        ));
        entry["variant"] = json!(variant.name());
        entry["kind"] = json!("Page");
        entry["size"] = json!(size);
        eprintln!(
            "{key}: median {:.2} ms, p95 {:.2} ms ({} runs)",
            entry["median_ms"].as_f64().unwrap_or(f64::NAN),
            entry["p95_ms"].as_f64().unwrap_or(f64::NAN),
            entry["n"]
        );
        run.push("measurements", entry);
    }
    Ok(())
}

// ---- the sweep -------------------------------------------------------------

pub fn cmd_sweep(args: &[String]) -> i32 {
    let Some(dir) = flag(args, "--dir") else {
        eprintln!("sweep needs --dir");
        return 2;
    };
    let dir = PathBuf::from(dir);
    let out = flag(args, "--out")
        .map(PathBuf::from)
        .unwrap_or_else(|| dir.join("sweep.json"));
    let steps: Vec<usize> = flag(args, "--steps")
        .unwrap_or_else(|| "7,20,50".into())
        .split(',')
        .filter_map(|s| s.parse().ok())
        .collect();
    let idle = flag(args, "--idle")
        .and_then(|s| s.parse().ok())
        .unwrap_or(300u64);
    let runs = flag(args, "--runs")
        .and_then(|s| s.parse().ok())
        .unwrap_or(200usize);
    let resume = has(args, "--resume");
    let result = block_on(async move { sweep(&dir, &out, &steps, idle, runs, resume).await });
    match result {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("{e}");
            1
        }
    }
}

fn brief(entry: &Value) -> String {
    format!(
        "create p95 {:.1} ms, replace p95 {:.1} ms, 60 creates p95 {:.1} ms, small create p95 {:.1} ms",
        entry["create_one"]["p95_ms"].as_f64().unwrap_or(f64::NAN),
        entry["replace_one"]["p95_ms"].as_f64().unwrap_or(f64::NAN),
        entry["create_60"]["p95_ms"].as_f64().unwrap_or(f64::NAN),
        entry["small_create"]["p95_ms"].as_f64().unwrap_or(f64::NAN),
    )
}

/// One round of writes: query 13 on `person`, and a create on a small other
/// object, with the indexes as they are now.
async fn round(
    store: &dyn Bench,
    next_write: &mut u64,
    runs: usize,
    events: bool,
) -> Result<Value, String> {
    let mut entry = measure_writes(store, next_write, runs, sweep_person, events).await?;
    entry["small_create"] = measure_small_create(store, next_write, runs, events).await?;
    Ok(entry)
}

async fn sweep(
    dir: &Path,
    out: &Path,
    steps: &[usize],
    idle_secs: u64,
    runs: usize,
    resume: bool,
) -> Result<(), String> {
    let (layout, load) = layout_of(dir).ok_or("no load.json: run `generate` first")?;
    let per = layout == "per";
    let store: Box<dyn Bench> = if per {
        Box::new(open_per(dir).await?)
    } else {
        Box::new(open_store(dir).await?)
    };
    let table = if per {
        table_of(object(OBJ_PERSON))
    } else {
        "crm_record".to_string()
    };
    let mut run = Run::start(
        out,
        json!({
            "layout": layout,
            "people": load["people"],
            "release": !cfg!(debug_assertions),
            "load": load,
            "sweep": [],
            "sizes": [],
        }),
        resume,
        runs,
        20,
    );
    if !resume {
        // Ids of the sweep's writes start high: `run` has used the low ones.
        run.next_write = 10_000_000;
        // Start from no index of the benchmark at all.
        let mut names: Vec<String> = vec![INDEX_B.name.to_string()];
        names.extend(INDEXES_C.iter().map(|i| i.name.to_string()));
        names.extend(INDEXES_D.iter().map(|i| i.name.to_string()));
        names.extend((1..=45).map(|n| format!("ix_x{n:02}")));
        let statements: Vec<String> = names.iter().map(|n| remove_statement(&table, n)).collect();
        exec(store.as_ref(), &statements.join(";\n")).await?;
    }
    let dsize = || dir_size(&store_dir(dir));

    // Step 0: no index.
    if !run.done("sweep", "0") {
        eprintln!("step 0: no index");
        let mut entry = round(store.as_ref(), &mut run.next_write, runs, true).await?;
        entry["key"] = json!("0");
        entry["indexes"] = json!(0);
        entry["dir_bytes"] = json!(dsize());
        entry["free_gib"] = json!(free_gib(dir));
        if per {
            entry["no_events"] = round(store.as_ref(), &mut run.next_write, runs, false).await?;
        }
        eprintln!("  {}", brief(&entry));
        let nw = run.next_write;
        entry["next_write"] = json!(nw);
        run.push("sweep", entry);
    }

    let mut have = 0usize;
    let mut first = true;
    for &step in steps {
        let list = sweep_indexes(per, step);
        let key = step.to_string();
        if run.done("sweep", &key) {
            have = step;
            first = false;
            continue;
        }
        let before = dsize();
        let mut each = Vec::new();
        let mut stopped: Option<String> = None;
        let started_all = Instant::now();
        for ix in list.iter().skip(have) {
            if let Some(free) = free_gib(dir) {
                if free < 10.0 {
                    stopped = Some(format!(
                        "stopped before {}: {free:.1} GiB free, below the 10 GiB limit",
                        ix.name
                    ));
                    break;
                }
            }
            let b = dsize();
            let started = Instant::now();
            exec(
                store.as_ref(),
                &define_statement(&table, &ix.name, &ix.fields),
            )
            .await?;
            let secs = started.elapsed().as_secs_f64();
            each.push(json!({"name": ix.name, "fields": ix.fields, "seconds": secs, "dir_growth": dsize() as i64 - b as i64}));
            eprintln!("  {} built in {secs:.1} s", ix.name);
        }
        let built = have + each.len();
        let build_seconds = started_all.elapsed().as_secs_f64();
        let after = dsize();
        eprintln!(
            "step {step}: {built} indexes, {build_seconds:.0} s, directory {before} -> {after} bytes, {:?} GiB free",
            free_gib(dir)
        );
        // Right after the build, then after the idle period.
        let mut entry = round(store.as_ref(), &mut run.next_write, runs, true).await?;
        eprintln!("  right after: {}", brief(&entry));
        entry["key"] = json!(key);
        entry["indexes"] = json!(built);
        entry["build_seconds"] = json!(build_seconds);
        entry["builds"] = json!(each);
        entry["dir_bytes_before"] = json!(before);
        entry["dir_bytes_after"] = json!(after);
        entry["dir_bytes"] = json!(dsize());
        entry["free_gib"] = json!(free_gib(dir));
        if let Some(why) = &stopped {
            entry["stopped"] = json!(why);
        }
        let nw = run.next_write;
        entry["next_write"] = json!(nw);
        run.push("sweep", entry);
        eprintln!("  idle {idle_secs} s");
        tokio::time::sleep(Duration::from_secs(idle_secs)).await;
        let mut idle = round(store.as_ref(), &mut run.next_write, runs, true).await?;
        eprintln!("  after idle: {}", brief(&idle));
        idle["key"] = json!(format!("{key}-idle"));
        idle["indexes"] = json!(built);
        idle["idle_seconds"] = json!(idle_secs);
        idle["dir_bytes"] = json!(dsize());
        if per && first {
            idle["no_events"] = round(store.as_ref(), &mut run.next_write, runs, false).await?;
        }
        let nw = run.next_write;
        idle["next_write"] = json!(nw);
        run.push("sweep", idle);
        first = false;
        have = built;
        if stopped.is_some() {
            eprintln!("{}", stopped.unwrap_or_default());
            break;
        }
    }
    run.record_size(dir, "end");
    eprintln!("done; results in {}", out.display());
    Ok(())
}
