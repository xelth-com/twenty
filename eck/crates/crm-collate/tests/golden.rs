//! Replays the golden sets: files `{"strings": [...], "order": [...]}` made by asking
//! Postgres (through `tools/pg-collate.sh order`) for the order of the strings. A set
//! replays when sorting the indices by `(sort_key, index)` gives `order` exactly.
//! Every set is replayed twice.

use crm_collate::{compare, sort_key};
use std::cmp::Ordering;
use std::path::PathBuf;

fn golden_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../contract/collation/golden")
}

fn show(s: &str) -> String {
    s.chars()
        .map(|c| {
            if (' '..='~').contains(&c) {
                c.to_string()
            } else {
                format!("{{U+{:04X}}}", c as u32)
            }
        })
        .collect()
}

struct Set {
    name: String,
    strings: Vec<String>,
    order: Vec<usize>, // 0-based
}

fn read_sets(prefix: &str) -> Vec<Set> {
    let mut names: Vec<String> = std::fs::read_dir(golden_dir())
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .filter(|n| n.starts_with(&format!("{prefix}-")) && n.ends_with(".json"))
        .collect();
    names.sort();
    names
        .into_iter()
        .map(|name| {
            let text = std::fs::read_to_string(golden_dir().join(&name)).unwrap();
            let v: serde_json::Value = serde_json::from_str(&text).unwrap();
            let strings: Vec<String> = v["strings"]
                .as_array()
                .unwrap()
                .iter()
                .map(|s| s.as_str().unwrap().to_string())
                .collect();
            let order: Vec<usize> = v["order"]
                .as_array()
                .unwrap()
                .iter()
                .map(|i| i.as_u64().unwrap() as usize - 1)
                .collect();
            Set {
                name,
                strings,
                order,
            }
        })
        .collect()
}

/// Number of adjacent pairs of the oracle's order that our keys do not put in order
/// (equal keys are ordered by index, as Postgres orders equal strings).
fn replay(set: &Set, report: &mut Vec<String>) -> usize {
    assert_eq!(set.order.len(), set.strings.len(), "{}", set.name);
    let mut seen = vec![false; set.strings.len()];
    for &i in &set.order {
        assert!(!seen[i], "{}: order repeats an index", set.name);
        seen[i] = true;
    }
    let keys: Vec<Vec<u8>> = set.strings.iter().map(|s| sort_key(s).unwrap()).collect();
    // the sorted indices must be exactly the oracle's order
    let mut idx: Vec<usize> = (0..keys.len()).collect();
    idx.sort_by(|&a, &b| keys[a].cmp(&keys[b]).then(a.cmp(&b)));
    let mut differing = 0;
    for w in set.order.windows(2) {
        let (a, b) = (w[0], w[1]);
        if keys[a].cmp(&keys[b]).then(a.cmp(&b)) != Ordering::Less {
            differing += 1;
            if report.len() < 8 {
                report.push(format!(
                    "{}: oracle puts {:?} before {:?}",
                    set.name,
                    show(&set.strings[a]),
                    show(&set.strings[b])
                ));
            }
        }
    }
    assert_eq!(
        idx, set.order,
        "{}: sorted indices differ from the oracle's order",
        set.name
    );
    // `compare` agrees with the keys on the adjacent pairs
    for w in set.order.windows(2) {
        let c = compare(&set.strings[w[0]], &set.strings[w[1]]).unwrap();
        assert!(
            c != Ordering::Greater,
            "{}: compare disagrees with the oracle",
            set.name
        );
    }
    differing
}

fn replay_kind(prefix: &str, sets: usize, strings: usize) {
    let all = read_sets(prefix);
    assert_eq!(all.len(), sets, "number of {prefix} sets");
    assert_eq!(
        all.iter().map(|s| s.strings.len()).sum::<usize>(),
        strings,
        "number of {prefix} strings"
    );
    for pass in 1..=2 {
        let mut report = Vec::new();
        let differing: usize = all.iter().map(|s| replay(s, &mut report)).sum();
        assert_eq!(
            differing,
            0,
            "pass {pass}: pairs out of order:\n{}",
            report.join("\n")
        );
    }
}

#[test]
fn chars_every_listed_character_and_5000_unlisted() {
    replay_kind("chars", 3, 55_710);
}

#[test]
fn generated_strings() {
    replay_kind("gen", 12, 240_000);
}

#[test]
fn real_values_from_the_corpus() {
    replay_kind("corpus", 2, 21_656);
}

#[test]
fn small_alphabets_exhaustively() {
    replay_kind("alpha", 3, 341 + 3_906 + 19_608);
}

#[test]
fn random_stress() {
    replay_kind("stress", 2, 40_000);
}

#[test]
fn random_code_points_from_all_of_unicode() {
    replay_kind("unicode", 8, 160_000);
}

#[test]
fn deep_runs_ideographs_and_ends_of_runs() {
    replay_kind("deep", 10, 200_000);
}
