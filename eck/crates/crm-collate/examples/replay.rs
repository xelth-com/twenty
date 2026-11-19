//! Replays golden-format files (`{"strings": [...], "order": [...]}`) against the keys and
//! prints the adjacent pairs of the oracle's order that the keys put the wrong way.
//!
//! `cargo run -p crm-collate --release --example replay -- FILE...` (env `LIMIT`: how many
//! pairs to print per file, default 10)

use crm_collate::sort_key;
use std::cmp::Ordering;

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

fn main() {
    let limit: usize = std::env::var("LIMIT")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(10);
    for path in std::env::args().skip(1) {
        let v: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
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
        let keys: Vec<Vec<u8>> = strings.iter().map(|s| sort_key(s).unwrap()).collect();
        let mut bad = 0;
        for w in order.windows(2) {
            if keys[w[0]].cmp(&keys[w[1]]).then(w[0].cmp(&w[1])) != Ordering::Less {
                bad += 1;
                if bad <= limit {
                    println!(
                        "oracle: {:?} < {:?}",
                        show(&strings[w[0]]),
                        show(&strings[w[1]])
                    );
                }
            }
        }
        println!(
            "{path}: {} strings, {bad} adjacent pairs out of order",
            strings.len()
        );
    }
}
