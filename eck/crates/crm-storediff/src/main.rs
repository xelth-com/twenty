use std::path::PathBuf;

use anyhow::{anyhow, Context, Result};
use crm_storediff::{compare, load_dir, summary, Options};

const USAGE: &str = "usage: crm-storediff --a <dir> --b <dir> --out <report.json> [--summary <file>] [--examples 2] [--depth 3] [--all]
  <dir>: a COPY of a store directory made by crm-import (it holds `store/` and `definitions.json`); the engine may write to what it opens
  --out: the JSON report; --summary: the text (default: next to --out); --all: list the types that are equal too";

struct Arguments {
    a: PathBuf,
    b: PathBuf,
    out: PathBuf,
    summary: Option<PathBuf>,
    examples: usize,
    depth: usize,
    all: bool,
}

fn parse(args: &[String]) -> Result<Arguments> {
    let mut a = None;
    let mut b = None;
    let mut out = None;
    let mut summary = None;
    let mut examples = 2;
    let mut depth = 3;
    let mut all = false;
    let mut iter = args.iter();
    while let Some(flag) = iter.next() {
        let mut value = |name: &str| -> Result<String> {
            iter.next()
                .cloned()
                .ok_or_else(|| anyhow!("{name} needs a value\n{USAGE}"))
        };
        match flag.as_str() {
            "--a" => a = Some(PathBuf::from(value("--a")?)),
            "--b" => b = Some(PathBuf::from(value("--b")?)),
            "--out" => out = Some(PathBuf::from(value("--out")?)),
            "--summary" => summary = Some(PathBuf::from(value("--summary")?)),
            "--examples" => examples = value("--examples")?.parse().context("--examples")?,
            "--depth" => depth = value("--depth")?.parse().context("--depth")?,
            "--all" => all = true,
            other => return Err(anyhow!("unknown argument {other}\n{USAGE}")),
        }
    }
    Ok(Arguments {
        a: a.ok_or_else(|| anyhow!("--a is required\n{USAGE}"))?,
        b: b.ok_or_else(|| anyhow!("--b is required\n{USAGE}"))?,
        out: out.ok_or_else(|| anyhow!("--out is required\n{USAGE}"))?,
        summary,
        examples,
        depth,
        all,
    })
}

/// The embedded engine needs worker threads with at least 10 MiB of stack; `block_on` alone would run on the main thread.
const WORKER_STACK_BYTES: usize = 10 * 1024 * 1024;

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let arguments = parse(&args)?;
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .thread_stack_size(WORKER_STACK_BYTES)
        .enable_all()
        .build()
        .context("cannot start the runtime")?;
    runtime.block_on(async move {
        tokio::spawn(run(arguments))
            .await
            .context("the comparison panicked")?
    })
}

async fn run(arguments: Arguments) -> Result<()> {
    let a = load_dir(&arguments.a, "A").await?;
    let b = load_dir(&arguments.b, "B").await?;
    let mut options = Options::default();
    options.examples = arguments.examples;
    options.depth = arguments.depth;
    options.content_keys = crm_storediff::default_content_keys();
    let report = compare(&a, &b, &options);
    std::fs::write(&arguments.out, serde_json::to_string_pretty(&report)?)
        .with_context(|| format!("writing {}", arguments.out.display()))?;
    let text = summary(&report, !arguments.all);
    let summary_path = arguments
        .summary
        .unwrap_or_else(|| arguments.out.with_extension("txt"));
    std::fs::write(&summary_path, &text)
        .with_context(|| format!("writing {}", summary_path.display()))?;
    println!(
        "report {}\nsummary {}",
        arguments.out.display(),
        summary_path.display()
    );
    Ok(())
}
