//! `run`: opens the store from disk and measures every query in every
//! variant, then the three writes with each index set.
//!
//! The order is fixed because the indexes are state of the store:
//!
//! 1. no index: variant A, then the writes;
//! 2. the workspace/object index: variant B, then the writes;
//! 3. B's index removed; variant C's indexes one by one (each timed, sized,
//!    and followed by the writes), then variants C-range and C.
//!
//! Results are written to the output file after every measurement, so a long
//! run that is cut off keeps what it has; `--resume` skips what is there.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use crm_store::{Bindings, Change, Data, ReplaceKind, Store, WriteBatch};
use serde_json::{json, Value};

use crate::generate::{self, dir_size, writes_key, writes_person, NOW};
use crate::queries::{
    self, define_statement, explained, intended_index, remove_statement, Ctx, IndexDef, Variant,
    INDEXES_C, INDEX_B, SPECS,
};
use crate::{block_on, flag, has, open_store, store_dir};

/// A read that runs longer than this is recorded as a timeout.
const READ_TIMEOUT: Duration = Duration::from_secs(300);

pub fn cmd_run(args: &[String]) -> i32 {
    let Some(dir) = flag(args, "--dir") else {
        eprintln!("run needs --dir");
        return 2;
    };
    let dir = PathBuf::from(dir);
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
    let only: Option<Vec<String>> =
        flag(args, "--only").map(|s| s.split(',').map(str::to_string).collect());
    let result = block_on(async move { run_all(&dir, &out, runs, warmup, resume, only).await });
    match result {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("{e}");
            1
        }
    }
}

struct Run {
    out: PathBuf,
    results: Value,
    resume: bool,
    runs: usize,
    warmup: usize,
    /// Next id of the write benchmark.
    next_write: u64,
}

impl Run {
    fn save(&self) {
        if let Err(e) = std::fs::write(
            &self.out,
            serde_json::to_string_pretty(&self.results).unwrap_or_default(),
        ) {
            eprintln!("cannot write {}: {e}", self.out.display());
        }
    }

    fn done(&self, list: &str, key: &str) -> bool {
        self.resume
            && self.results[list]
                .as_array()
                .is_some_and(|a| a.iter().any(|m| m["key"] == key))
    }

    fn push(&mut self, list: &str, entry: Value) {
        if let Some(a) = self.results[list].as_array_mut() {
            a.push(entry);
        }
        self.save();
    }
}

async fn run_all(
    dir: &Path,
    out: &Path,
    runs: usize,
    warmup: usize,
    resume: bool,
    only: Option<Vec<String>>,
) -> Result<(), String> {
    let load: Value = std::fs::read_to_string(dir.join("load.json"))
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .ok_or("no load.json in the directory: run `generate` first")?;
    let people = load["people"].as_u64().ok_or("load.json has no people")? as usize;
    eprintln!("building the query context for {people} people");
    let ctx = Ctx::new(people);

    let store = open_store(dir).await?;
    let mut run = Run {
        out: out.to_path_buf(),
        results: json!({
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
        next_write: 0,
    };
    if resume {
        if let Some(old) = std::fs::read_to_string(out)
            .ok()
            .and_then(|s| serde_json::from_str::<Value>(&s).ok())
        {
            run.results = old;
        }
        // Ids of the write benchmark already used by an earlier run.
        run.next_write = run.results["writes"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|w| w["next_write"].as_u64())
            .max()
            .unwrap_or(0);
    }
    let wanted = |id: &str| only.as_ref().is_none_or(|o| o.iter().any(|x| x == id));

    // Start from no index at all, unless resuming.
    if !resume {
        for name in std::iter::once(INDEX_B.name).chain(INDEXES_C.iter().map(|i| i.name)) {
            exec(&store, &remove_statement(name)).await?;
        }
    }
    run.record_size(dir, "start");

    // ---- A: no index -----------------------------------------------------
    run.reads(&store, &ctx, Variant::A, &wanted).await?;
    if wanted("W") {
        run.second_workspace(&store, Variant::A).await?;
        run.writes(&store, "no index").await?;
    }

    // ---- B: the workspace/object index ------------------------------------
    run.define(&store, dir, &INDEX_B).await?;
    run.reads(&store, &ctx, Variant::B, &wanted).await?;
    if wanted("W") {
        run.writes(&store, "ix_ws_obj").await?;
    }

    // ---- C: the indexes that fit ------------------------------------------
    exec(&store, &remove_statement(INDEX_B.name)).await?;
    for ix in INDEXES_C {
        run.define(&store, dir, ix).await?;
        if wanted("W") {
            run.writes(&store, &format!("+{}", ix.name)).await?;
        }
    }
    run.reads(&store, &ctx, Variant::CRange, &wanted).await?;
    run.reads(&store, &ctx, Variant::C, &wanted).await?;
    run.reads(&store, &ctx, Variant::CHint, &wanted).await?;
    if wanted("W") {
        run.second_workspace(&store, Variant::C).await?;
        // The same writes again with everything defined: how much of the
        // p95 is the machine (other processes were running) and how much
        // the indexes.
        run.writes(&store, "all indexes, repeated").await?;
    }
    run.record_size(dir, "end");
    eprintln!("done; results in {}", out.display());
    Ok(())
}

async fn exec(store: &dyn Store, statement: &str) -> Result<(), String> {
    store
        .read(statement, Bindings::new())
        .await
        .map(|_| ())
        .map_err(|e| format!("`{statement}` failed: {e}"))
}

/// The data flow of an `EXPLAIN` (leaf first) as `IndexScan(ix_pos) > Limit`,
/// and the names of the indexes it scans. The explain is compact JSON whose
/// keys are sorted, so a node's children come before its own `operator`.
fn planner_of(explain: &str) -> (String, Vec<String>) {
    let mut parts = Vec::new();
    let mut used: Vec<String> = Vec::new();
    let mut pending: Option<String> = None;
    let mut rest = explain;
    loop {
        let op = rest.find("\"operator\":\"");
        let ix = rest.find("\"index\":\"");
        let next = match (op, ix) {
            (Some(o), Some(i)) if i < o => (false, i),
            (Some(o), _) => (true, o),
            (None, Some(i)) => (false, i),
            (None, None) => break,
        };
        let marker = if next.0 {
            "\"operator\":\""
        } else {
            "\"index\":\""
        };
        let from = next.1 + marker.len();
        let Some(len) = rest[from..].find('"') else {
            break;
        };
        let name = rest[from..from + len].to_string();
        rest = &rest[from + len..];
        if next.0 {
            if let Some(ix) = pending.take() {
                if !used.contains(&ix) {
                    used.push(ix.clone());
                }
                parts.push(format!("{name}({ix})"));
            } else {
                parts.push(name);
            }
        } else {
            pending = Some(name);
        }
    }
    (parts.join(" > "), used)
}

fn percentile(sorted: &[f64], p: f64) -> f64 {
    if sorted.is_empty() {
        return f64::NAN;
    }
    let rank = (p * sorted.len() as f64).ceil() as usize;
    sorted[rank.clamp(1, sorted.len()) - 1]
}

fn stats(times: &mut [f64]) -> Value {
    times.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    json!({
        "n": times.len(),
        "min_ms": times.first().copied().unwrap_or(f64::NAN),
        "median_ms": percentile(times, 0.5),
        "p95_ms": percentile(times, 0.95),
        "max_ms": times.last().copied().unwrap_or(f64::NAN),
    })
}

/// The number of rows a statement returned: the length of the first
/// result's array, or the `n` of a count.
fn rows_of(out: &[Value]) -> Value {
    if out.len() > 1 {
        let rows: usize = out.iter().filter_map(|v| v.as_array()).map(Vec::len).sum();
        return json!({"rows": rows});
    }
    match out.first() {
        Some(Value::Array(a)) => {
            if let Some(n) = a.first().and_then(|r| r.get("n")).and_then(Value::as_u64) {
                json!({"count": n})
            } else {
                json!({"rows": a.len()})
            }
        }
        Some(Value::Null) | None => json!({"rows": 0}),
        Some(_) => json!({"rows": 1}),
    }
}

impl Run {
    fn people(&self) -> u64 {
        self.results["people"].as_u64().unwrap_or(0)
    }

    fn record_size(&mut self, dir: &Path, phase: &str) {
        let bytes = dir_size(&store_dir(dir));
        self.push("sizes", json!({"phase": phase, "bytes": bytes}));
    }

    /// Defines one index, timed, with the growth of the store directory.
    async fn define(&mut self, store: &dyn Store, dir: &Path, ix: &IndexDef) -> Result<(), String> {
        if self.done("indexes", ix.name) {
            return Ok(());
        }
        let before = dir_size(&store_dir(dir));
        eprintln!("defining {} ...", ix.name);
        let started = Instant::now();
        exec(store, &define_statement(ix)).await?;
        let seconds = started.elapsed().as_secs_f64();
        let after = dir_size(&store_dir(dir));
        eprintln!("  built in {seconds:.1} s, directory {before} -> {after} bytes");
        self.push(
            "indexes",
            json!({
                "key": ix.name, "name": ix.name, "fields": ix.fields, "serves": ix.serves,
                "build_seconds": seconds, "dir_bytes_before": before, "dir_bytes_after": after,
            }),
        );
        Ok(())
    }

    /// Every query of the package in one variant.
    async fn reads(
        &mut self,
        store: &dyn Store,
        ctx: &Ctx,
        variant: Variant,
        wanted: &(dyn Fn(&str) -> bool + Sync),
    ) -> Result<(), String> {
        for spec in SPECS {
            if !wanted(spec.id) {
                continue;
            }
            if spec.id == "Q10s" && !matches!(variant, Variant::C | Variant::CHint) {
                continue;
            }
            // C-range is A's statement with the indexes present: it is a
            // full scan again, so at 1,000,000 records a sample of the
            // queries shows that the planner ignores the indexes from a key
            // range, and the rest is not repeated.
            if variant == Variant::CRange
                && self.people() >= 500_000
                && !matches!(spec.id, "Q1" | "Q2" | "Q5" | "Q8l" | "Q11a")
            {
                continue;
            }
            let key = format!("{}/{}", spec.id, variant.name());
            if self.done("measurements", &key) {
                continue;
            }
            if variant == Variant::CHint {
                // Only for a query whose plain C plan did not use its index.
                let Some(ix) = intended_index(spec.id) else {
                    continue;
                };
                let c_key = format!("{}/C", spec.id);
                let used = self.results["measurements"]
                    .as_array()
                    .and_then(|a| a.iter().find(|m| m["key"] == c_key))
                    .is_some_and(|m| {
                        m["indexes_used"]
                            .as_array()
                            .is_some_and(|u| u.iter().any(|x| x == ix))
                            && !m["planner"].as_str().unwrap_or_default().contains("Bitmap")
                    });
                if used {
                    continue;
                }
            }
            eprintln!("{key}  {}", spec.title);
            let make = |run: usize| queries::statement(ctx, spec.id, variant, run);
            let entry = self.measure(store, &make).await;
            let mut entry = entry;
            entry["key"] = json!(key);
            entry["query"] = json!(spec.id);
            entry["title"] = json!(spec.title);
            entry["variant"] = json!(variant.name());
            entry["kind"] = json!(format!("{:?}", spec.kind));
            let (plan, used) = planner_of(entry["explain"].as_str().unwrap_or_default());
            entry["planner"] = json!(plan);
            entry["indexes_used"] = json!(used);
            eprintln!(
                "    median {:.1} ms  p95 {:.1} ms  max {:.1} ms  ({} runs) {}",
                entry["median_ms"].as_f64().unwrap_or(f64::NAN),
                entry["p95_ms"].as_f64().unwrap_or(f64::NAN),
                entry["max_ms"].as_f64().unwrap_or(f64::NAN),
                entry["n"],
                entry["result"]
            );
            self.push("measurements", entry);
        }
        Ok(())
    }

    /// `runs` timed runs after `warmup` untimed ones (fewer of both when one
    /// run is slow: the slowness is the finding), and the `EXPLAIN` of run 0.
    async fn measure(
        &self,
        store: &dyn Store,
        make: &(dyn Fn(usize) -> (String, Bindings) + Sync),
    ) -> Value {
        let (text, bindings) = make(0);
        let explain =
            match tokio::time::timeout(READ_TIMEOUT, store.read(&explained(&text), bindings)).await
            {
                Ok(Ok(v)) => serde_json::to_string(&v).unwrap_or_default(),
                Ok(Err(e)) => format!("EXPLAIN refused: {e}"),
                Err(_) => "EXPLAIN timed out".to_string(),
            };

        // The first run decides how many there are to be.
        let first_started = Instant::now();
        let (text, bindings) = make(0);
        let first = tokio::time::timeout(READ_TIMEOUT, store.read(&text, bindings)).await;
        let first_ms = first_started.elapsed().as_secs_f64() * 1000.0;
        let mut result = match &first {
            Ok(Ok(out)) => rows_of(out),
            Ok(Err(e)) => {
                return json!({
                    "n": 0, "error": e.to_string(), "text": text, "explain": explain,
                    "median_ms": null, "p95_ms": null, "max_ms": null, "min_ms": null,
                })
            }
            Err(_) => {
                return json!({
                    "n": 0, "error": "timed out", "timeout_s": READ_TIMEOUT.as_secs(),
                    "text": text, "explain": explain,
                    "median_ms": null, "p95_ms": null, "max_ms": null, "min_ms": null,
                })
            }
        };
        let (warmup, runs) = if first_ms > 2000.0 {
            (0, self.runs.min(7))
        } else if first_ms > 500.0 {
            (self.warmup.min(2), self.runs.min(30))
        } else {
            (self.warmup, self.runs)
        };
        let mut times = Vec::with_capacity(runs);
        if warmup == 0 {
            times.push(first_ms);
        }
        for i in 1..(warmup + runs + usize::from(warmup == 0)) {
            let (text, bindings) = make(i);
            let started = Instant::now();
            let out = tokio::time::timeout(READ_TIMEOUT, store.read(&text, bindings)).await;
            let ms = started.elapsed().as_secs_f64() * 1000.0;
            match out {
                Ok(Ok(out)) => {
                    if i >= warmup {
                        times.push(ms);
                    }
                    if i + 1 == warmup + runs {
                        result = rows_of(&out);
                    }
                }
                _ => break,
            }
            if times.len() >= runs {
                break;
            }
        }
        let mut entry = stats(&mut times);
        entry["warmup"] = json!(warmup);
        entry["result"] = result;
        entry["text"] = json!(text);
        entry["explain"] = json!(explain);
        entry["first_ms"] = json!(first_ms);
        entry
    }

    /// Query 1 on the second workspace's 10,000 people, in form A (no index)
    /// or C (with the indexes).
    async fn second_workspace(
        &mut self,
        store: &dyn Store,
        variant: Variant,
    ) -> Result<(), String> {
        let key = format!("Q1-W2/{}", variant.name());
        if self.done("measurements", &key) {
            return Ok(());
        }
        let make = |_run: usize| queries::second_workspace_first_page(variant);
        let mut entry = self.measure(store, &make).await;
        let (plan, used) = planner_of(entry["explain"].as_str().unwrap_or_default());
        entry["planner"] = json!(plan);
        entry["indexes_used"] = json!(used);
        entry["key"] = json!(key);
        entry["query"] = json!("Q1-W2");
        entry["title"] = json!("first page by position, in the second workspace (10,000 people)");
        entry["variant"] = json!(variant.name());
        entry["kind"] = json!("Page");
        self.push("measurements", entry);
        Ok(())
    }

    /// Query 13: one create, one replace (read, then `Replace` at its
    /// revision), a batch of 60 creates - each `runs` times, with the events
    /// the store writes.
    async fn writes(&mut self, store: &dyn Store, phase: &str) -> Result<(), String> {
        if self.done("writes", phase) {
            return Ok(());
        }
        eprintln!("writes: {phase}");
        let runs = self.runs;
        let statuses = ["NEW", "CONTACTED", "QUALIFIED"];
        let batch = |changes: Vec<Change>| WriteBatch {
            at: NOW.to_string(),
            actor: json!({"source": "crm-bench"}),
            changes,
        };

        // create one
        let mut keys = Vec::with_capacity(runs);
        let mut create = Vec::with_capacity(runs);
        for i in 0..runs + 5 {
            let (key, data) = writes_person(self.next_write, statuses[i % 3]);
            self.next_write += 1;
            let started = Instant::now();
            store
                .apply(batch(vec![Change::Create { key, data }]))
                .await
                .map_err(|e| format!("create failed: {e}"))?;
            if i >= 5 {
                create.push(started.elapsed().as_secs_f64() * 1000.0);
                keys.push(key);
            }
        }

        // replace one: read it, then replace at its revision
        let mut replace = Vec::with_capacity(runs);
        let mut read_replace = Vec::with_capacity(runs);
        for (i, key) in keys.iter().enumerate() {
            let started = Instant::now();
            let out = store
                .read(
                    "SELECT rev, data FROM type::record('crm_record', $k)",
                    crate::queries::bind_one("k", json!(key.to_id())),
                )
                .await
                .map_err(|e| format!("read before replace failed: {e}"))?;
            let row = out
                .first()
                .and_then(|r| r.as_array())
                .and_then(|a| a.first())
                .ok_or("the row to replace is missing")?;
            let rev = row["rev"].as_u64().ok_or("no rev")?;
            let mut data: Data = row["data"].as_object().cloned().ok_or("no data")?;
            data.insert("status".into(), json!(statuses[(i + 1) % 3]));
            data.insert("jobTitle".into(), json!(format!("Replaced {i}")));
            data.insert("updatedAt".into(), json!(NOW));
            let apply_started = Instant::now();
            store
                .apply(batch(vec![Change::Replace {
                    key: *key,
                    data,
                    expect: rev,
                    kind: ReplaceKind::Updated,
                }]))
                .await
                .map_err(|e| format!("replace failed: {e}"))?;
            replace.push(apply_started.elapsed().as_secs_f64() * 1000.0);
            read_replace.push(started.elapsed().as_secs_f64() * 1000.0);
        }

        // a batch of 60 creates
        let mut sixty = Vec::with_capacity(runs);
        for i in 0..runs + 3 {
            let mut changes = Vec::with_capacity(60);
            for j in 0..60 {
                let (key, data) = writes_person(self.next_write, statuses[j % 3]);
                self.next_write += 1;
                changes.push(Change::Create { key, data });
            }
            let started = Instant::now();
            store
                .apply(batch(changes))
                .await
                .map_err(|e| format!("batch failed: {e}"))?;
            if i >= 3 {
                sixty.push(started.elapsed().as_secs_f64() * 1000.0);
            }
        }
        let _ = generate::writes_key;
        let _ = writes_key;
        let mut entry = json!({
            "key": phase,
            "phase": phase,
            "create_one": stats(&mut create),
            "replace_one": stats(&mut replace),
            "read_and_replace": stats(&mut read_replace),
            "create_60": stats(&mut sixty),
        });
        eprintln!(
            "  create p95 {:.1} ms, replace p95 {:.1} ms, 60 creates p95 {:.1} ms",
            entry["create_one"]["p95_ms"].as_f64().unwrap_or(f64::NAN),
            entry["replace_one"]["p95_ms"].as_f64().unwrap_or(f64::NAN),
            entry["create_60"]["p95_ms"].as_f64().unwrap_or(f64::NAN),
        );
        entry["next_write"] = json!(self.next_write);
        self.push("writes", entry);
        Ok(())
    }
}
