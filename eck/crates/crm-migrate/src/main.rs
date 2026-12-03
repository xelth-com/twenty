//! `crm-migrate --live <dir> --seed <dir> --upgraded-seed <dir> --out <dir> [--report <file>]`
//!
//! Exit 0: the new store is at `--out`. Exit 3: the store is refused, by name (nothing is at `--out`). Exit 2: a failure
//! that is not the store's, or a bad command line.

use std::path::PathBuf;
use std::process::ExitCode;

use crm_migrate::{migrate, Inputs, MigrateError, Options, Stop, StopPoint};

const USAGE: &str = "usage: crm-migrate --live <store dir> --seed <seed import dir> --upgraded-seed <upgraded seed import dir> --out <new dir> [--report <file>]
  each dir holds `store/` and `definitions.json` as crm-import leaves them; they are copied before they are opened, and --out must not exist
  for the failure runs: --stop-at <reading|building|activation> fails the run at that point (and cleans up as for any failure); --crash-at <point> ends the process there at once, as a kill would (exit 86, nothing cleaned up)";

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
            if let Some(path) = report {
                if let Err(e) = std::fs::write(&path, &text) {
                    eprintln!("crm-migrate: cannot write {}: {e}", path.display());
                    return ExitCode::from(2);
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
