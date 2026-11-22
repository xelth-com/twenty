//! The recordings of WP-064a as a table: every recorded mutation case whose stored "before" can be rebuilt from the recordings of
//! its run, run through the rule, against the recorded answer and, for the events part, the recorded frames (`tests/common`).
//! The table fails on any case that is different; what the rule refuses by name is counted per reason, not compared.

mod common;

use std::collections::BTreeMap;

use common::{compare, table, DECISIONS};

#[derive(Default)]
struct Tally {
    equal: Vec<String>,
    different: Vec<String>,
    by_name: BTreeMap<String, Vec<String>>,
    /// recorded as accepted, the rule says unsupported for a reason that is a gap, not a decision
    gaps: Vec<String>,
}

#[test]
fn the_recordings_as_a_table() {
    let t = table();
    let mut tally = Tally::default();
    let mut per_part: BTreeMap<String, (usize, usize, usize)> = BTreeMap::new();
    let cases = t.cases["cases"].as_array().cloned().unwrap_or_default();
    for case in &cases {
        let name = case["case"].as_str().unwrap_or_default().to_string();
        let part = case["file"].as_str().unwrap_or_default().split('/').next().unwrap_or_default().to_string();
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
                    tally.by_name.entry(format!("gap:{code}")).or_default().push(name);
                }
                slot.1 += 1;
            }
            Err(msg) => {
                tally.different.push(format!("{name}: {msg}"));
                slot.2 += 1;
            }
        }
    }
    println!("cases {} | equal {} | refused by name {} | different {}", cases.len(), tally.equal.len(), tally.by_name.values().map(Vec::len).sum::<usize>(), tally.different.len());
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
    assert!(tally.different.is_empty(), "{} cases differ from their recordings", tally.different.len());
}
