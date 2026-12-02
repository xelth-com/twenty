//! The recordings of WP-064a as a table: every recorded mutation case whose stored "before" can be rebuilt from the recordings of
//! its run, run through the rule, against the recorded answer and, for the events part, the recorded frames (`tests/common`).
//! The table fails on any case that is different; what the rule refuses by name is counted per reason, not compared.

mod common;

use std::collections::BTreeMap;

use common::{compare, compare_via, plural_of, table, DECISIONS};

#[derive(Default)]
struct Tally {
    equal: Vec<String>,
    different: Vec<String>,
    by_name: BTreeMap<String, Vec<String>>,
    /// recorded as accepted, the rule says unsupported for a reason that is a gap, not a decision
    gaps: Vec<String>,
}

#[test]
#[ignore = "the rule's recordings and worlds are v2.59.3 view rows (visibility, deletedAt); the rows are v2.65.1's and the writes are recorded again in WP-071 stage 6"]
fn the_recordings_as_a_table() {
    let t = table();
    let mut tally = Tally::default();
    let mut per_part: BTreeMap<String, (usize, usize, usize)> = BTreeMap::new();
    let cases = t.cases["cases"].as_array().cloned().unwrap_or_default();
    for case in &cases {
        let name = case["case"].as_str().unwrap_or_default().to_string();
        let part = case["file"]
            .as_str()
            .unwrap_or_default()
            .split('/')
            .next()
            .unwrap_or_default()
            .to_string();
        let slot = per_part.entry(part).or_default();
        match compare(&t, case) {
            Ok(_) => {
                tally.equal.push(name);
                slot.0 += 1;
            }
            Err(msg) if msg.starts_with("unsupported:") => {
                let code = msg.split(':').nth(1).unwrap_or_default().to_string();
                if DECISIONS.contains(&code.as_str()) {
                    tally.by_name.entry(code).or_default().push(name);
                } else {
                    tally.gaps.push(format!("{name}: {msg}"));
                    tally
                        .by_name
                        .entry(format!("gap:{code}"))
                        .or_default()
                        .push(name);
                }
                slot.1 += 1;
            }
            Err(msg) => {
                tally.different.push(format!("{name}: {msg}"));
                slot.2 += 1;
            }
        }
    }
    // the recordings of the singular mutations, as evidence for the plural clauses
    let mut via = (0usize, Vec::<String>::new(), Vec::<String>::new());
    for case in &cases {
        if plural_of(case["op"].as_str().unwrap_or_default()).is_none() {
            continue;
        }
        let name = case["case"].as_str().unwrap_or_default().to_string();
        match compare_via(&t, case, true) {
            Ok(_) => via.0 += 1,
            Err(m) if m.starts_with("unsupported:") => via.1.push(format!("{name}: {m}")),
            Err(m) => via.2.push(format!("{name}: {m}")),
        }
    }
    println!(
        "via the plural mutation: equal {}, refused by name {}, different {}",
        via.0,
        via.1.len(),
        via.2.len()
    );
    for m in &via.1 {
        println!("  via-plural by name {m}");
    }
    for m in &via.2 {
        println!("  DIFFERENT via plural {m}");
    }
    assert!(
        via.2.is_empty(),
        "{} singular cases differ from their recordings when run as the plural",
        via.2.len()
    );
    println!(
        "cases {} | equal {} | refused by name {} | different {}",
        cases.len(),
        tally.equal.len(),
        tally.by_name.values().map(Vec::len).sum::<usize>(),
        tally.different.len()
    );
    for (p, (e, n, d)) in &per_part {
        println!("  {p}: equal {e}, refused by name {n}, different {d}");
    }
    for (code, v) in &tally.by_name {
        println!("  by name [{code}]: {}", v.len());
    }
    for g in &tally.gaps {
        println!("  GAP {g}");
    }
    for d in &tally.different {
        println!("  DIFFERENT {d}");
    }
    assert!(
        tally.different.is_empty(),
        "{} cases differ from their recordings",
        tally.different.len()
    );
}
