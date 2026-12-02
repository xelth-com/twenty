//! Acceptance 2 of WP-062, pure: every `/metadata` read operation of the recorded corpus whose root
//! fields are state reads is read from the state built from the committed full-selection answers and
//! compared with its recorded answer. Counted: read, equal, refused by reason, different.

mod common;

use std::collections::BTreeMap;
use std::fs;

use crm_state::reader::{Outcome, Reader};
use serde_json::Value;

#[allow(dead_code)]
fn first_diff(a: &Value, b: &Value, path: &str) -> Option<String> {
    match (a, b) {
        (Value::Object(x), Value::Object(y)) => {
            for (k, v) in x {
                match y.get(k) {
                    None => return Some(format!("{path}/{k}: only in ours")),
                    Some(w) => {
                        if let Some(d) = first_diff(v, w, &format!("{path}/{k}")) {
                            return Some(d);
                        }
                    }
                }
            }
            y.keys()
                .find(|k| !x.contains_key(*k))
                .map(|k| format!("{path}/{k}: only in the recorded answer"))
        }
        (Value::Array(x), Value::Array(y)) => {
            if x.len() != y.len() {
                return Some(format!("{path}: {} items against {}", x.len(), y.len()));
            }
            x.iter()
                .zip(y)
                .enumerate()
                .find_map(|(i, (p, q))| first_diff(p, q, &format!("{path}/{i}")))
        }
        _ if a == b => None,
        _ => Some(format!("{path}: {} against {}", short(a), short(b))),
    }
}

/// Every path at which two JSON values differ (an array of another length is one difference).
fn all_diffs(a: &Value, b: &Value, path: &str, out: &mut Vec<String>) {
    match (a, b) {
        (Value::Object(x), Value::Object(y)) => {
            for (k, v) in x {
                match y.get(k) {
                    None => out.push(format!("{path}/{k}: only in ours")),
                    Some(w) => all_diffs(v, w, &format!("{path}/{k}"), out),
                }
            }
            for k in y.keys().filter(|k| !x.contains_key(*k)) {
                out.push(format!("{path}/{k}: only in the recorded answer"));
            }
        }
        (Value::Array(x), Value::Array(y)) if x.len() == y.len() => {
            for (i, (p, q)) in x.iter().zip(y).enumerate() {
                all_diffs(p, q, &format!("{path}/{i}"), out);
            }
        }
        (Value::Array(x), Value::Array(y)) => {
            out.push(format!("{path}: {} items against {}", x.len(), y.len()))
        }
        _ if a == b => {}
        _ => out.push(format!("{path}: {} against {}", short(a), short(b))),
    }
}

fn short(v: &Value) -> String {
    let s = v.to_string();
    if s.len() > 60 {
        format!("{}...", s.chars().take(60).collect::<String>())
    } else {
        s
    }
}

#[derive(Default)]
struct Tally {
    requests: usize,
    equal: usize,
    refused: BTreeMap<String, usize>,
    different: Vec<String>,
}

#[test]
fn the_corpus_reads_of_workspace_state() {
    let schema = common::schema();
    let cfg = common::config();
    let runs = common::runs(&cfg);
    let (state, _) = common::normalise(&schema, &runs);
    let reader = Reader::new(&schema, &cfg, &state);

    let mut per_op: BTreeMap<String, Tally> = BTreeMap::new();
    let mut drift: BTreeMap<String, usize> = BTreeMap::new();
    let mut set_lists = 0usize;
    let mut not_state = 0usize;
    for session in [
        "01-navigation",
        "02-table-views",
        "03-record-pages",
        "04-search-and-filters",
        "05-kanban-and-groups",
    ] {
        let text = fs::read_to_string(
            common::eck().join(format!("corpus/{}/{session}.jsonl", common::release())),
        )
        .unwrap();
        for line in text.lines() {
            let rec: Value = serde_json::from_str(line).unwrap();
            if rec["request"]["path"] != "/metadata" {
                continue;
            }
            let body = &rec["request"]["body"];
            let Some(query) = body.get("query").and_then(Value::as_str) else {
                continue;
            };
            let op_name = body.get("operationName").and_then(Value::as_str);
            let variables = body.get("variables").cloned().unwrap_or(Value::Null);
            let Ok(roots) = reader.root_fields(query, op_name) else {
                continue;
            };
            if !roots.iter().all(|r| cfg.is_served(r)) {
                not_state += 1;
                continue;
            }
            let label = op_name.unwrap_or("(anonymous)").to_string();
            let t = per_op.entry(label).or_default();
            t.requests += 1;
            let seq = rec["seq"].as_u64().unwrap();
            match reader.read(query, op_name, &variables) {
                Ok(Outcome::Answered(data)) => {
                    // the lists whose order is not contract: sets of rows by id (`common::as_sets`), every other list in order
                    let mut got = serde_json::json!({ "data": data });
                    let want = &rec["response"]["body"];
                    set_lists += common::as_sets(&mut got, want);
                    let (got_text, want_text) = (got.to_string(), want.to_string());
                    if got_text == want_text {
                        t.equal += 1;
                    } else {
                        let mut all = Vec::new();
                        all_diffs(&got, want, "", &mut all);
                        for d in &all {
                            let shape = d
                                .split(": ")
                                .next()
                                .unwrap_or("")
                                .split('/')
                                .map(|p| {
                                    if p.chars().all(|c| c.is_ascii_digit()) && !p.is_empty() {
                                        "*"
                                    } else {
                                        p
                                    }
                                })
                                .collect::<Vec<_>>()
                                .join("/");
                            *drift.entry(shape).or_insert(0) += 1;
                        }
                        let d = if all.is_empty() {
                            "key order".to_string()
                        } else {
                            format!(
                                "{} difference(s): {}",
                                all.len(),
                                all.iter().take(4).cloned().collect::<Vec<_>>().join(" | ")
                            )
                        };
                        t.different.push(format!("{session} #{seq}: {d}"));
                    }
                }
                Ok(Outcome::AnsweredWithErrors { errors, data }) => {
                    let got = serde_json::json!({ "errors": errors, "data": data });
                    let (got_text, want_text) =
                        (got.to_string(), rec["response"]["body"].to_string());
                    if got_text == want_text {
                        t.equal += 1;
                    } else {
                        t.different.push(format!(
                            "{session} #{seq}: answered NOT_FOUND, not as recorded"
                        ));
                    }
                }
                Ok(Outcome::Invalid(e)) => t
                    .different
                    .push(format!("{session} #{seq}: invalid: {}", e.message)),
                Err(e) => *t.refused.entry(e.to_string()).or_insert(0) += 1,
            }
        }
    }

    let (mut read, mut equal, mut refused, mut different) = (0, 0, 0, 0);
    println!("not state reads (some root field is not served): {not_state}");
    for (op, t) in &per_op {
        let r: usize = t.refused.values().sum();
        read += t.requests;
        equal += t.equal;
        refused += r;
        different += t.different.len();
        println!(
            "{op}: {} requests, {} equal, {r} refused, {} different",
            t.requests,
            t.equal,
            t.different.len()
        );
        for (why, n) in &t.refused {
            println!(
                "    refused x{n}: {}",
                why.chars().take(230).collect::<String>()
            );
        }
        for d in &t.different {
            println!("    DIFFERENT {d}");
        }
    }
    println!("TOTAL read {read}, equal {equal}, refused {refused}, different {different}");
    println!("differing paths: {drift:?}");
    println!("lists compared as sets : {set_lists}");

    assert_eq!((read, equal, refused, different), (93, 43, 18, 32));
    // The 32 differences are drift between two stacks of one release, not defects (doc 17 section 1.1): the corpus was recorded on the
    // clone that the v2.65.1 image upgraded, the answers the state is built from are the pinned stack's, whose own upgrade made the
    // same things again - the ids and universal identifiers of the views and their rows (so the view lists no longer pair), the
    // widgets' `updatedAt`, the command menu items' ids and the SDK checksum of `core`. The state replay against the live reference
    // is the oracle (`native-state-replay.mjs`); here the operations that differ are pinned, and no other one may.
    let differing: BTreeMap<&str, usize> = per_op
        .iter()
        .filter(|(_, t)| !t.different.is_empty())
        .map(|(op, t)| (op.as_str(), t.different.len()))
        .collect();
    let expected: BTreeMap<&str, usize> = [
        ("FindAllRecordPageLayouts", 5),
        ("FindAllViews", 5),
        ("FindManyCommandMenuItems", 5),
        ("FindManyNavigationMenuItems", 5),
        ("FindMinimalMetadata", 5),
        ("GetApplicationSdkClientChecksums", 7),
    ]
    .into_iter()
    .collect();
    assert_eq!(differing, expected);
    let refusals: BTreeMap<&str, usize> = [("argument-form", 13), ("not-imported", 5)]
        .into_iter()
        .collect();
    let mut got: BTreeMap<&str, usize> = BTreeMap::new();
    for t in per_op.values() {
        for (why, n) in &t.refused {
            *got.entry(why.split(':').next().unwrap()).or_insert(0) += n;
        }
    }
    assert_eq!(got, refusals);
}
