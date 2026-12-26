//! Reads the event log of a store directory and checks it (WP-037): `cargo run -p crm-exec --example events -- <store dir>
//! [--since <seq>] [--dump <file>]` (`--dump`: every event as a line of JSON). Stop the gateway first: the store is opened by one process at a time.
//!
//! Checks: `seq` rises by one; every event of a batch has the batch's `at` and `actor`; a record's events follow the
//! life of a record (a `created` event gives it a `before` of nothing and an `after`; `destroyed` an `after` of nothing;
//! nothing follows a `destroyed` until the id is created again; a record is never `deleted` twice without a `restored`).
//! Prints the number of events per kind and the number of batches, and exits 1 when anything is wrong.

use std::collections::HashMap;
use std::io::{BufWriter, Write};
use std::path::PathBuf;
use std::time::Duration;

use crm_store::{EventKind, Options, StandaloneStore, Store};

fn main() {
    let mut args = std::env::args().skip(1);
    let dir = PathBuf::from(
        args.next()
            .expect("usage: events <store dir> [--since <seq>]"),
    );
    let mut since = 0u64;
    let mut dump = None;
    while let Some(arg) = args.next() {
        if arg == "--since" {
            since = args
                .next()
                .and_then(|s| s.parse().ok())
                .expect("--since needs a number");
        }
        if arg == "--dump" {
            let file = args.next().expect("--dump needs a file");
            dump = Some(BufWriter::new(
                std::fs::File::create(file).expect("the dump opens"),
            ));
        }
    }
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .thread_stack_size(10 * 1024 * 1024)
        .enable_all()
        .build()
        .unwrap();
    let ok = runtime.block_on(async move { tokio::spawn(check(dir, since, dump)).await.unwrap() });
    std::process::exit(if ok { 0 } else { 1 });
}

fn model_of(kind: &EventKind) -> serde_json::Value {
    match kind {
        EventKind::Model(edit) => serde_json::json!({
            "change": edit.change, "rules": edit.rules, "edited": edit.edited,
            "revisionBefore": edit.revision_before, "revisionAfter": edit.revision_after,
        }),
        _ => serde_json::Value::Null,
    }
}

async fn check(dir: PathBuf, since: u64, mut dump: Option<BufWriter<std::fs::File>>) -> bool {
    let store = StandaloneStore::open_existing(
        &dir,
        Options {
            query_timeout: Duration::from_secs(60),
        },
    )
    .await
    .expect("the store opens (is the gateway still running?)");
    let mut after = since;
    let mut kinds: HashMap<&'static str, usize> = HashMap::new();
    let mut batches: HashMap<String, (String, String)> = HashMap::new();
    let mut life: HashMap<(String, String), &'static str> = HashMap::new(); // (object, id) -> last kind
    let mut problems = Vec::new();
    let mut total = 0usize;
    loop {
        let events = store.events_after(after, 500).await.unwrap();
        if events.is_empty() {
            break;
        }
        for event in events {
            if let Some(dump) = &mut dump {
                let line = serde_json::json!({
                    "seq": event.seq, "batch": event.batch, "at": event.at, "object": event.key.object, "id": event.key.id,
                    "kind": event.kind.as_str(), "before": event.before, "after": event.after, "actor": event.actor,
                    "model": model_of(&event.kind),
                });
                writeln!(dump, "{line}").expect("the dump is written");
            }
            if event.seq != after + 1 && after != since {
                problems.push(format!("seq {} follows {after}", event.seq));
            }
            after = event.seq;
            total += 1;
            *kinds.entry(event.kind.as_str()).or_default() += 1;
            let identity = (event.actor.to_string(), event.at.clone());
            match batches.get(&event.batch) {
                Some(first) if *first != identity => problems.push(format!(
                    "batch {} has two actors or instants (seq {})",
                    event.batch, event.seq
                )),
                Some(_) => {}
                None => {
                    batches.insert(event.batch.clone(), identity);
                }
            }
            let Some(id) = event.key.id else {
                match &event.kind {
                    EventKind::Model(edit) if edit.edited > 0 && event.before.is_none() => {}
                    _ => problems.push(format!(
                        "seq {}: an event of no record that edits none",
                        event.seq
                    )),
                }
                continue;
            };
            let key = (event.key.object.to_string(), id.to_string());
            let previous = life.get(&key).copied();
            match &event.kind {
                EventKind::Model(_) => problems.push(format!(
                    "seq {}: a model event of one record {}",
                    event.seq, key.1
                )),
                EventKind::Created => {
                    if event.before.is_some() || event.after.is_none() {
                        problems.push(format!(
                            "seq {}: a created event needs an after and no before",
                            event.seq
                        ));
                    }
                    if matches!(previous, Some(p) if p != "destroyed") {
                        problems.push(format!(
                            "seq {}: created over a live record {}",
                            event.seq, key.1
                        ));
                    }
                }
                EventKind::Destroyed => {
                    if event.after.is_some() || event.before.is_none() {
                        problems.push(format!(
                            "seq {}: a destroyed event needs a before and no after",
                            event.seq
                        ));
                    }
                    if previous == Some("destroyed") {
                        problems.push(format!("seq {}: destroyed twice {}", event.seq, key.1));
                    }
                }
                EventKind::Deleted => {
                    if previous == Some("deleted") {
                        problems.push(format!(
                            "seq {}: soft-deleted twice without a restore {}",
                            event.seq, key.1
                        ));
                    }
                    if previous == Some("destroyed") {
                        problems.push(format!(
                            "seq {}: a change after destroy {}",
                            event.seq, key.1
                        ));
                    }
                }
                EventKind::Updated | EventKind::Restored => {
                    if previous == Some("destroyed") {
                        problems.push(format!(
                            "seq {}: a change after destroy {}",
                            event.seq, key.1
                        ));
                    }
                }
            }
            life.insert(key, event.kind.as_str());
        }
    }
    let mut counts: Vec<_> = kinds.into_iter().collect();
    counts.sort();
    println!(
        "events {total} (seq {} to {after}) in {} batches: {}",
        since + 1,
        batches.len(),
        counts
            .iter()
            .map(|(k, n)| format!("{k} {n}"))
            .collect::<Vec<_>>()
            .join(", ")
    );
    for problem in problems.iter().take(20) {
        println!("PROBLEM {problem}");
    }
    println!(
        "{}",
        if problems.is_empty() {
            "the event log is consistent"
        } else {
            "the event log has problems"
        }
    );
    problems.is_empty()
}
