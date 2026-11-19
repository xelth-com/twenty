//! `crm-bench`: WP-043 - does one `crm_record` table answer a CRM's everyday
//! queries fast enough at 100,000 and at 1,000,000 records?
//!
//! ```text
//! crm-bench generate --people N --dir DIR      build and load the data set
//! crm-bench run --dir DIR [--out FILE]         measure every query and variant
//! crm-bench report [FILE...]                   the result tables, as Markdown
//! crm-bench sql --dir DIR [--bind k=json]... "STATEMENT"
//!                                              one statement, for exploring
//! ```
//!
//! Run it with `--release`; a debug build measures the debug build.

mod bench;
mod generate;
mod onetable;
mod per;
mod perobject;
mod queries;
mod report;
mod run;

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use crm_store::Store;

use crate::onetable::{OneTableStore, Options};

/// The store's own timeout, long enough for an index build at 1,000,000
/// records. Reads are bounded by the benchmark's own, shorter, timeout.
pub const STORE_TIMEOUT: Duration = Duration::from_secs(6 * 3600);

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let code = match args.first().map(String::as_str) {
        Some("generate") => cmd_generate(&args[1..]),
        Some("run") => run::cmd_run(&args[1..]),
        Some("small") => per::cmd_small(&args[1..]),
        Some("sweep") => per::cmd_sweep(&args[1..]),
        Some("report") => report::cmd_report(&args[1..]),
        Some("sql") => cmd_sql(&args[1..]),
        _ => {
            eprintln!("{}", USAGE);
            2
        }
    };
    std::process::exit(code);
}

const USAGE: &str = "usage:
  crm-bench generate --people N --dir DIR [--layout one|per] [--batch N]
  crm-bench small --dir DIR [--out FILE]
  crm-bench sweep --dir DIR [--out FILE] [--steps 7,20,50] [--idle 300] [--resume]
  crm-bench run --dir DIR [--out FILE] [--runs 200] [--warmup 20] [--resume]
  crm-bench report [FILE...]
  crm-bench sql --dir DIR [--bind name=json]... \"STATEMENT\"";

/// The value after `--name`, if given.
pub fn flag(args: &[String], name: &str) -> Option<String> {
    args.iter()
        .position(|a| a == name)
        .and_then(|i| args.get(i + 1).cloned())
}

pub fn has(args: &[String], name: &str) -> bool {
    args.iter().any(|a| a == name)
}

/// A multi-threaded runtime whose worker threads have 10 MiB of stack, as the
/// store requires (also in release); the work runs as a task on it.
pub fn block_on<F>(body: F) -> F::Output
where
    F: std::future::Future + Send + 'static,
    F::Output: Send + 'static,
{
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(4)
        .thread_stack_size(10 * 1024 * 1024)
        .enable_all()
        .build()
        .expect("tokio runtime");
    runtime.block_on(async { tokio::spawn(body).await.expect("benchmark task") })
}

pub fn store_dir(dir: &Path) -> PathBuf {
    dir.join("store")
}

pub async fn open_store(dir: &Path) -> Result<OneTableStore, String> {
    OneTableStore::open(
        &store_dir(dir),
        Options {
            query_timeout: STORE_TIMEOUT,
        },
    )
    .await
    .map_err(|e| format!("cannot open the store in {}: {e}", dir.display()))
}

fn cmd_generate(args: &[String]) -> i32 {
    let (Some(people), Some(dir)) = (flag(args, "--people"), flag(args, "--dir")) else {
        eprintln!("{USAGE}");
        return 2;
    };
    let Ok(people) = people.replace('_', "").parse::<usize>() else {
        eprintln!("--people must be a number");
        return 2;
    };
    let dir = PathBuf::from(dir);
    if store_dir(&dir).exists() {
        eprintln!("{} already holds a store; delete it first", dir.display());
        return 1;
    }
    if let Err(e) = std::fs::create_dir_all(&dir) {
        eprintln!("cannot create {}: {e}", dir.display());
        return 1;
    }
    let layout = flag(args, "--layout").unwrap_or_else(|| "one".into());
    let batch_size = flag(args, "--batch")
        .and_then(|s| s.parse().ok())
        .unwrap_or(generate::LOAD_BATCH);
    let result = block_on(async move {
        let report = if layout == "per" {
            per::generate_per(people, &dir, batch_size).await?
        } else {
            let store = open_store(&dir).await?;
            eprintln!(
                "loading {people} people through Store::apply, {} rows per batch",
                generate::LOAD_BATCH
            );
            let started = Instant::now();
            let rows = generate::load(&store, people, started)
                .await
                .map_err(|e| format!("load failed: {e}"))?;
            let seconds = started.elapsed().as_secs_f64();
            drop(store);
            let bytes = generate::dir_size(&store_dir(&dir));
            serde_json::json!({
                "layout": "one",
                "people": people,
                "rows": rows,
                "seconds": seconds,
                "rows_per_second": rows as f64 / seconds,
                "bytes_on_disk": bytes,
                "batch_size": generate::LOAD_BATCH,
                "events": true,
            })
        };
        std::fs::write(
            dir.join("load.json"),
            serde_json::to_string_pretty(&report).unwrap_or_default(),
        )
        .map_err(|e| e.to_string())?;
        println!("{report:#}");
        Ok::<(), String>(())
    });
    match result {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("{e}");
            1
        }
    }
}

fn cmd_sql(args: &[String]) -> i32 {
    let Some(dir) = flag(args, "--dir") else {
        eprintln!("{USAGE}");
        return 2;
    };
    let Some(statement) = args.last().cloned() else {
        return 2;
    };
    let mut bindings = crm_store::Bindings::new();
    for (i, a) in args.iter().enumerate() {
        if a == "--bind" {
            if let Some((k, v)) = args.get(i + 1).and_then(|s| s.split_once('=')) {
                let value = serde_json::from_str(v).unwrap_or(serde_json::Value::String(v.into()));
                bindings.insert(k.to_string(), value);
            }
        }
    }
    let dir = PathBuf::from(dir);
    let result = block_on(async move {
        let store = open_store(&dir).await?;
        let started = Instant::now();
        let out = store
            .read(&statement, bindings)
            .await
            .map_err(|e| format!("{e}"))?;
        eprintln!("{:.1} ms", started.elapsed().as_secs_f64() * 1000.0);
        println!("{}", serde_json::to_string_pretty(&out).unwrap_or_default());
        Ok::<(), String>(())
    });
    match result {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("{e}");
            1
        }
    }
}
