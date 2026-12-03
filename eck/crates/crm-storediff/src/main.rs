use std::path::PathBuf;

use anyhow::{anyhow, Context, Result};
use crm_storediff::{
    check_continuity, check_rev_against_live, compare, continuity_summary, load_continuity_dir,
    load_dir, summary, Options,
};

const USAGE: &str = "usage: crm-storediff --a <dir> --b <dir> --out <report.json> [--summary <file>] [--examples 2] [--depth 3] [--all]
  <dir>: a COPY of a store directory made by crm-import (it holds `store/` and `definitions.json`); the engine may write to what it opens
  --out: the JSON report; --summary: the text (default: next to --out); --all: list the types that are equal too
  --a-label / --b-label: how the report names the two stores (default A and B)
  --dump <part>/<type> (marks/<name> for a mark): also write every row of that type of both stores to <out>.<part>.<type>.json (for reading by hand; repeatable)
  --live <dir>: A is a store migrated from the store at <dir> and B the expected store: the revisions of A's records are checked against <dir>'s own and `$rev` is left out of the comparison (the report says how many rows differ from B's and from <dir>'s)
  --continuity: A is a live store and B the store migrated from it: sessions, password and key hashes, login tokens, the throttle rows and the two journals are compared inside the program (counts and equal / different only; no hash or event content is shown); writes --out and the summary, nothing else
  ids the two stores made independently for one row (paired by universalIdentifier or the content key) are put into every reference to them before rows are compared";

struct Arguments {
    a: PathBuf,
    b: PathBuf,
    out: PathBuf,
    summary: Option<PathBuf>,
    examples: usize,
    depth: usize,
    all: bool,
    dump: Vec<String>,
    live: Option<PathBuf>,
    continuity: bool,
    a_label: String,
    b_label: String,
}

fn parse(args: &[String]) -> Result<Arguments> {
    let mut a = None;
    let mut b = None;
    let mut out = None;
    let mut summary = None;
    let mut examples = 2;
    let mut depth = 3;
    let mut all = false;
    let mut dump = Vec::new();
    let mut live = None;
    let mut continuity = false;
    let mut a_label = "A".to_string();
    let mut b_label = "B".to_string();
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
            "--dump" => dump.push(value("--dump")?),
            "--live" => live = Some(PathBuf::from(value("--live")?)),
            "--continuity" => continuity = true,
            "--a-label" => a_label = value("--a-label")?,
            "--b-label" => b_label = value("--b-label")?,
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
        dump,
        live,
        continuity,
        a_label,
        b_label,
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

async fn run_continuity(arguments: Arguments) -> Result<()> {
    let live = load_continuity_dir(&arguments.a, &arguments.a_label).await?;
    let other = load_continuity_dir(&arguments.b, &arguments.b_label).await?;
    let report = check_continuity(&live, &other);
    std::fs::write(&arguments.out, serde_json::to_string_pretty(&report)?)
        .with_context(|| format!("writing {}", arguments.out.display()))?;
    let text = continuity_summary(&report);
    let summary_path = arguments
        .summary
        .unwrap_or_else(|| arguments.out.with_extension("txt"));
    std::fs::write(&summary_path, &text)
        .with_context(|| format!("writing {}", summary_path.display()))?;
    print!("{text}");
    Ok(())
}

async fn run(arguments: Arguments) -> Result<()> {
    if arguments.continuity {
        return run_continuity(arguments).await;
    }
    let a = load_dir(&arguments.a, &arguments.a_label).await?;
    let b = load_dir(&arguments.b, &arguments.b_label).await?;
    let options = Options {
        examples: arguments.examples,
        depth: arguments.depth,
        content_keys: crm_storediff::default_content_keys(),
        ignore_record_rev: arguments.live.is_some(),
        ..Options::default()
    };
    let mut report = compare(&a, &b, &options);
    if let Some(live_dir) = &arguments.live {
        let live = load_dir(live_dir, "live").await?;
        report.rev_against_live = Some(check_rev_against_live(&a, &live, Some(&b)));
    }
    std::fs::write(&arguments.out, serde_json::to_string_pretty(&report)?)
        .with_context(|| format!("writing {}", arguments.out.display()))?;
    let text = summary(&report, !arguments.all);
    for spec in &arguments.dump {
        let (part, ty) = spec
            .split_once('/')
            .ok_or_else(|| anyhow!("--dump {spec}: expected <part>/<type>"))?;
        let path =
            arguments
                .out
                .with_extension(format!("{}.{}.json", part, ty.replace([':', '/'], "_")));
        let document = if part == "marks" {
            serde_json::json!({"a": a.marks.get(ty), "b": b.marks.get(ty)})
        } else {
            let rows = |snapshot: &crm_storediff::Snapshot| {
                snapshot
                    .parts
                    .get(part)
                    .and_then(|types| types.get(ty))
                    .cloned()
                    .unwrap_or_default()
            };
            serde_json::json!({"a": rows(&a), "b": rows(&b)})
        };
        std::fs::write(&path, serde_json::to_string_pretty(&document)?)
            .with_context(|| format!("writing {}", path.display()))?;
    }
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
