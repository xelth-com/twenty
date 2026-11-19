//! `report`: result files in, Markdown tables out. The bars are the package's,
//! fixed before anything was measured; they are not options.

use serde_json::Value;

/// A bar: 95th percentile, in milliseconds, at 100,000 and at 1,000,000 records.
struct Bar {
    name: &'static str,
    at_100k: f64,
    at_1m: f64,
}

const PAGE: Bar = Bar {
    name: "a page of 60",
    at_100k: 100.0,
    at_1m: 500.0,
};
const COUNT: Bar = Bar {
    name: "a filtered count",
    at_100k: 300.0,
    at_1m: 2000.0,
};
const WRITE_ONE: Bar = Bar {
    name: "one create or replace",
    at_100k: 30.0,
    at_1m: 50.0,
};
const WRITE_60: Bar = Bar {
    name: "a batch of 60 creates",
    at_100k: 200.0,
    at_1m: 300.0,
};

fn bar_ms(bar: &Bar, people: u64) -> f64 {
    if people >= 500_000 {
        bar.at_1m
    } else {
        bar.at_100k
    }
}

fn bar_for(kind: &str) -> &'static Bar {
    match kind {
        "Count" => &COUNT,
        _ => &PAGE,
    }
}

fn fmt_ms(v: &Value) -> String {
    match v.as_f64() {
        Some(x) if x >= 100.0 => format!("{x:.0}"),
        Some(x) if x >= 10.0 => format!("{x:.1}"),
        Some(x) => format!("{x:.2}"),
        None => "-".to_string(),
    }
}

fn verdict(p95: &Value, bar: f64) -> &'static str {
    match p95.as_f64() {
        Some(x) if x <= bar => "pass",
        Some(_) => "FAIL",
        None => "FAIL (no answer)",
    }
}

fn result_text(v: &Value) -> String {
    if let Some(e) = v["error"].as_str() {
        return format!("error: {e}");
    }
    if let Some(n) = v["result"]["count"].as_u64() {
        return format!("count {n}");
    }
    match v["result"]["rows"].as_u64() {
        Some(n) => format!("{n} rows"),
        None => "-".into(),
    }
}

/// The result files kept next to the notes, found from the repository root
/// or from `eck/`.
fn kept_results() -> Vec<String> {
    for dir in ["eck/docs/notes", "docs/notes"] {
        let Ok(entries) = std::fs::read_dir(dir) else {
            continue;
        };
        let mut found: Vec<String> = entries
            .flatten()
            .map(|e| e.path())
            .filter(|p| {
                p.file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| n.starts_with("one-table-results-") && n.ends_with(".json"))
            })
            .map(|p| p.to_string_lossy().into_owned())
            .collect();
        found.sort();
        if !found.is_empty() {
            return found;
        }
    }
    Vec::new()
}

/// `report [FILE...]`: with no file, the results kept next to the notes.
pub fn cmd_report(args: &[String]) -> i32 {
    let args: Vec<String> = if args.is_empty() {
        kept_results()
    } else {
        args.to_vec()
    };
    if args.is_empty() {
        eprintln!("report needs one or more result files (none found in docs/notes)");
        return 2;
    }
    for path in &args {
        let Some(doc) = std::fs::read_to_string(path)
            .ok()
            .and_then(|s| serde_json::from_str::<Value>(&s).ok())
        else {
            eprintln!("cannot read {path}");
            return 1;
        };
        print_one(path, &doc);
    }
    0
}

fn print_one(path: &str, doc: &Value) {
    let people = doc["people"].as_u64().unwrap_or(0);
    println!("## {people} people ({path})\n");
    let load = &doc["load"];
    println!(
        "Layout {}. Load: {} rows ({} per batch, {}) in {:.0} s = {:.0} rows/s; {:.2} GiB on disk afterwards. Release build: {}.\n",
        doc["layout"].as_str().unwrap_or("one"),
        load["rows"],
        load["batch_size"],
        if load["events"].as_bool().unwrap_or(true) {
            "through `Store::apply`, with events"
        } else {
            "bulk INSERT, no events"
        },
        load["seconds"].as_f64().unwrap_or(f64::NAN),
        load["rows_per_second"].as_f64().unwrap_or(f64::NAN),
        load["bytes_on_disk"].as_f64().unwrap_or(0.0) / (1024.0 * 1024.0 * 1024.0),
        doc["release"],
    );
    println!(
        "Largest company: {} people; {} small companies used for Q8s.\n",
        doc["largest_company_people"], doc["small_companies"]
    );

    let empty = Vec::new();
    let ms = doc["measurements"].as_array().unwrap_or(&empty);

    println!("### Reads: median / p95 in ms, per variant\n");
    println!("Variants: A = key range, no index; B = workspace/object filter with an index on those two; C-range = A's statement with C's indexes defined; C = workspace/object filter with C's indexes, the planner's own choice; C-hint = C with `WITH INDEX`, measured where C's plan did not use the index meant for the query; D = a table per object, no index; D-ix = layout D with its indexes, the planner's own choice; D-hint = D-ix with `WITH INDEX` where its plan did not use the index meant for the query. A dash means not measured. `runs` is the number of timed runs of the best variant.\n");
    let cols: Vec<&str> = ["A", "B", "C-range", "C", "C-hint", "D", "D-ix", "D-hint"]
        .iter()
        .copied()
        .filter(|c| ms.iter().any(|m| m["variant"] == *c))
        .collect();
    println!(
        "| Query | {} | best | runs | bar p95 | verdict |",
        cols.join(" | ")
    );
    println!("|---|{}---|---|---|---|", "---|".repeat(cols.len()));
    let mut ids: Vec<&str> = Vec::new();
    for m in ms {
        let q = m["query"].as_str().unwrap_or("?");
        if !ids.contains(&q) {
            ids.push(q);
        }
    }
    for q in &ids {
        let of = |variant: &str| {
            ms.iter()
                .find(|m| m["query"] == *q && m["variant"] == variant)
        };
        let cell = |variant: &str| match of(variant) {
            Some(m) if m["p95_ms"].is_null() => "no answer".to_string(),
            Some(m) => format!("{} / {}", fmt_ms(&m["median_ms"]), fmt_ms(&m["p95_ms"])),
            None => "-".to_string(),
        };
        let mut best: Option<&Value> = None;
        for m in ms.iter().filter(|m| m["query"] == *q) {
            let better = match (
                m["p95_ms"].as_f64(),
                best.and_then(|b| b["p95_ms"].as_f64()),
            ) {
                (Some(_), None) => true,
                (Some(a), Some(b)) => a < b,
                _ => false,
            };
            if better || best.is_none() {
                best = Some(m);
            }
        }
        let Some(b) = best else { continue };
        let bar = bar_ms(bar_for(b["kind"].as_str().unwrap_or("Page")), people);
        let bar = if q.starts_with('S') { 100.0 } else { bar };
        println!(
            "| {} {} | {} | {} | {} | {} | {} |",
            q,
            b["title"].as_str().unwrap_or(""),
            cols.iter().map(|c| cell(c)).collect::<Vec<_>>().join(" | "),
            b["variant"].as_str().unwrap_or("?"),
            b["n"],
            bar,
            verdict(&b["p95_ms"], bar),
        );
    }

    println!("\n### What the planner did\n");
    println!("Leaf first, `>` is the data flow. A `Sort` means the ordering was done on rows the scan produced; a scan with no `Sort` after it delivered the order itself.\n");
    println!("| Query | variant | plan | returned |");
    println!("|---|---|---|---|");
    for m in ms {
        if matches!(
            m["variant"].as_str(),
            Some("B" | "C" | "C-hint" | "D" | "D-ix" | "D-hint")
        ) {
            println!(
                "| {} | {} | {} | {} |",
                m["query"].as_str().unwrap_or("?"),
                m["variant"].as_str().unwrap_or("?"),
                squeeze(m["planner"].as_str().unwrap_or("")),
                result_text(m)
            );
        }
    }

    println!("\n### Writes (query 13), each with its event\n");
    println!("| Index state | create one p95 ms | replace one p95 ms | read + replace p95 ms | 60 creates p95 ms | create median | replace median | 60 median |");
    println!("|---|---|---|---|---|---|---|---|");
    for w in doc["writes"].as_array().unwrap_or(&empty) {
        println!(
            "| {} | {} | {} | {} | {} | {} | {} | {} |",
            w["phase"].as_str().unwrap_or("?"),
            cell(&w["create_one"]["p95_ms"], bar_ms(&WRITE_ONE, people)),
            cell(&w["replace_one"]["p95_ms"], bar_ms(&WRITE_ONE, people)),
            fmt_ms(&w["read_and_replace"]["p95_ms"]),
            cell(&w["create_60"]["p95_ms"], bar_ms(&WRITE_60, people)),
            fmt_ms(&w["create_one"]["median_ms"]),
            fmt_ms(&w["replace_one"]["median_ms"]),
            fmt_ms(&w["create_60"]["median_ms"]),
        );
    }
    println!(
        "\nBars: create or replace one {} ms, 60 creates {} ms (p95).\n",
        bar_ms(&WRITE_ONE, people),
        bar_ms(&WRITE_60, people)
    );
    let _ = (WRITE_ONE.name, WRITE_60.name, PAGE.name, COUNT.name);

    if let Some(sweep) = doc["sweep"].as_array().filter(|a| !a.is_empty()) {
        println!("### Index sweep: writes on `person`, p95 ms (median in brackets)\n");
        println!("`when` is right after the build, or after an idle period. `small create` is a create on a small other object while the indexes exist. `no events` is the same create without the event (layout D only).\n");
        println!("| indexes | when | build s | store GiB | create one | replace one | 60 creates | small create | create, no events |");
        println!("|---|---|---|---|---|---|---|---|---|");
        for e in sweep {
            let idle = e["idle_seconds"].as_u64();
            let two = |v: &Value| format!("{} ({})", fmt_ms(&v["p95_ms"]), fmt_ms(&v["median_ms"]));
            let no_ev = if e["no_events"].is_null() {
                "-".to_string()
            } else {
                two(&e["no_events"]["create_one"])
            };
            println!(
                "| {} | {} | {} | {:.2} | {} | {} | {} | {} | {} |",
                e["indexes"],
                match idle {
                    Some(s) => format!("after {s} s idle"),
                    None if e["indexes"] == 0 => "no index".to_string(),
                    None => "right after the build".to_string(),
                },
                e["build_seconds"]
                    .as_f64()
                    .map_or("-".to_string(), |x| format!("{x:.0}")),
                e["dir_bytes"].as_f64().unwrap_or(0.0) / (1024.0 * 1024.0 * 1024.0),
                two(&e["create_one"]),
                two(&e["replace_one"]),
                two(&e["create_60"]),
                two(&e["small_create"]),
                no_ev,
            );
        }
        println!();
    }

    println!("### Indexes\n");
    println!("| Index | fields | build s | directory growth MiB |");
    println!("|---|---|---|---|");
    for i in doc["indexes"].as_array().unwrap_or(&empty) {
        let grow = (i["dir_bytes_after"].as_f64().unwrap_or(0.0)
            - i["dir_bytes_before"].as_f64().unwrap_or(0.0))
            / (1024.0 * 1024.0);
        println!(
            "| {} | {} | {:.1} | {:.0} |",
            i["name"].as_str().unwrap_or("?"),
            i["fields"].as_str().unwrap_or(""),
            i["build_seconds"].as_f64().unwrap_or(f64::NAN),
            grow
        );
    }
    println!("\n### Store directory size\n");
    // The first "start" and the last "end": a resumed run records both again.
    let sizes = doc["sizes"].as_array().unwrap_or(&empty);
    let first = sizes.iter().find(|s| s["phase"] == "start");
    let last = sizes.iter().rev().find(|s| s["phase"] == "end");
    for (what, s) in [
        ("before the first index", first),
        ("after everything", last),
    ] {
        if let Some(s) = s {
            println!(
                "- {what}: {:.2} GiB",
                s["bytes"].as_f64().unwrap_or(0.0) / (1024.0 * 1024.0 * 1024.0)
            );
        }
    }
    println!();
}

fn cell(v: &Value, bar: f64) -> String {
    format!("{} ({})", fmt_ms(v), verdict(v, bar))
}

/// Collapses runs of the same step: `a > a > a` becomes `a x3`.
fn squeeze(plan: &str) -> String {
    let mut out: Vec<(String, usize)> = Vec::new();
    for step in plan.split(" > ") {
        match out.last_mut() {
            Some((last, n)) if last == step => *n += 1,
            _ => out.push((step.to_string(), 1)),
        }
    }
    out.iter()
        .map(|(s, n)| {
            if *n > 1 {
                format!("{s} x{n}")
            } else {
                s.clone()
            }
        })
        .collect::<Vec<_>>()
        .join(" > ")
}
