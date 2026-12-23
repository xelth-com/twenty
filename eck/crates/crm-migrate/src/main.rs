//! `crm-migrate --live <dir> --seed <dir> --upgraded-seed <dir> --out <dir> [--report <file>]`
//!
//! Exit 0: the new store is at `--out` (also when the report could not be written at the end: a warning says so). Exit 3:
//! the store is refused, by name (nothing is at `--out`). Exit 2: a failure that is not the store's, a report that cannot be
//! written (seen before anything is done), or a bad command line.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use crm_migrate::{left_behind_note, migrate, Inputs, MigrateError, Options, Stop, StopPoint};

const USAGE: &str = "usage: crm-migrate --live <store dir> --seed <seed import dir> --upgraded-seed <upgraded seed import dir> --out <new dir> [--report <file>]
  each dir holds `store/` and `definitions.json` as crm-import leaves them; they are copied before they are opened, and --out must not exist
  no engine may hold any of the three (stop the gateway first); the report's directory must exist when the run starts, so it cannot be --out
  for the failure runs: --stop-at <reading|building|activation> fails the run at that point (and cleans up as for any failure); --crash-at <point> ends the process there at once, as a kill would (exit 86, nothing cleaned up)";

/// Can a file be written at `path`? A file that is there is left as it is; one that is not is not left there.
fn check_writable(path: &Path) -> std::io::Result<()> {
    let mut options = std::fs::OpenOptions::new();
    options.write(true);
    match options.clone().create_new(true).open(path) {
        Ok(file) => {
            drop(file);
            std::fs::remove_file(path)
        }
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => options.open(path).map(drop),
        Err(e) => Err(e),
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut live = None;
    let mut seed = None;
    let mut upgraded = None;
    let mut out = None;
    let mut report = None;
    let mut stop = None;
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        let mut value = |name: &str| {
            iter.next()
                .map(PathBuf::from)
                .ok_or_else(|| format!("{name} needs a value"))
        };
        let taken = match arg.as_str() {
            "--live" => value("--live").map(|v| live = Some(v)),
            "--seed" => value("--seed").map(|v| seed = Some(v)),
            "--upgraded-seed" => value("--upgraded-seed").map(|v| upgraded = Some(v)),
            "--out" => value("--out").map(|v| out = Some(v)),
            "--report" => value("--report").map(|v| report = Some(v)),
            "--stop-at" | "--crash-at" => value(arg).and_then(|v| {
                let point = StopPoint::parse(&v.to_string_lossy())
                    .ok_or_else(|| format!("{arg} takes reading, building or activation"))?;
                stop = Some(Stop {
                    point,
                    abrupt: arg == "--crash-at",
                });
                Ok(())
            }),
            other => Err(format!("unknown argument {other}")),
        };
        if let Err(message) = taken {
            eprintln!("crm-migrate: {message}\n{USAGE}");
            return ExitCode::from(2);
        }
    }
    let (Some(live), Some(seed), Some(upgraded_seed), Some(out)) = (live, seed, upgraded, out)
    else {
        eprintln!("crm-migrate: --live, --seed, --upgraded-seed and --out are required\n{USAGE}");
        return ExitCode::from(2);
    };
    if let Some(path) = &report {
        if let Err(e) = check_writable(path) {
            eprintln!(
                "crm-migrate: cannot write the report {}: {e}; nothing was done",
                path.display()
            );
            return ExitCode::from(2);
        }
    }
    let runtime = match tokio::runtime::Builder::new_multi_thread()
        .worker_threads(4)
        .thread_stack_size(10 * 1024 * 1024)
        .enable_all()
        .build()
    {
        Ok(runtime) => runtime,
        Err(e) => {
            eprintln!("crm-migrate: cannot start the runtime: {e}");
            return ExitCode::from(2);
        }
    };
    let inputs = Inputs {
        live,
        seed,
        upgraded_seed,
    };
    let now = crm_import::import::now();
    let result = runtime.block_on(async move {
        match tokio::spawn(async move {
            let options = Options {
                stop,
                ..Options::default()
            };
            migrate(&inputs, &out, &now, &options).await
        })
        .await
        {
            Ok(result) => result,
            Err(e) => Err(MigrateError::Failed(anyhow::anyhow!(
                "the run panicked: {e}"
            ))),
        }
    });
    match result {
        Ok(done) => {
            let text = serde_json::to_string_pretty(&done.to_json()).unwrap_or_default();
            println!("{text}");
            for (name, rows) in &done.unproven_types {
                eprintln!(
                    "crm-migrate: warning: the type {name} had no row in the seed and has native ones ({rows}): they are carried, and nothing shows whether the upgrade would change them"
                );
            }
            if let Some(note) = left_behind_note(&done.left_behind) {
                eprintln!("crm-migrate: warning: {note}");
            }
            if let Some(path) = report {
                if let Err(e) = std::fs::write(&path, &text) {
                    eprintln!(
                        "crm-migrate: warning: the new store is complete, but the report {} could not be written: {e}",
                        path.display()
                    );
                }
            }
            ExitCode::SUCCESS
        }
        Err(MigrateError::Refused(refusal)) => {
            eprintln!(
                "crm-migrate: refused: {} - {}",
                refusal.name, refusal.message
            );
            ExitCode::from(3)
        }
        Err(MigrateError::Failed(e)) => {
            eprintln!("crm-migrate: {e:#}");
            ExitCode::from(2)
        }
    }
}
