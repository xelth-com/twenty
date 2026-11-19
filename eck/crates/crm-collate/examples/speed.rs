//! Speed of `sort_key` and `compare` on the golden strings, and the size of the table.
//!
//! `cargo run -p crm-collate --release --example speed`

use std::time::Instant;

fn main() {
    let dir =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../contract/collation/golden");
    let mut strings: Vec<String> = Vec::new();
    let mut files: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|e| e == "json"))
        .collect();
    files.sort();
    for f in files {
        let v: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(f).unwrap()).unwrap();
        strings.extend(
            v["strings"]
                .as_array()
                .unwrap()
                .iter()
                .map(|s| s.as_str().unwrap().to_string()),
        );
    }
    println!(
        "{} golden strings, table {} bytes in the binary",
        strings.len(),
        crm_collate::TABLE_BYTES.len()
    );
    // the first call reads the table
    let t = Instant::now();
    let _ = crm_collate::sort_key("a").unwrap();
    println!("table read once: {:?}", t.elapsed());

    let bytes: usize = strings.iter().map(|s| s.len()).sum();
    for round in 1..=3 {
        let t = Instant::now();
        let mut total = 0usize;
        for s in &strings {
            total += crm_collate::sort_key(s).unwrap().len();
        }
        let dt = t.elapsed().as_secs_f64();
        println!(
            "round {round}: sort_key {:.0} strings/s, {:.1} MB/s of text, mean key {:.1} bytes for mean text {:.1} bytes",
            strings.len() as f64 / dt,
            bytes as f64 / dt / 1e6,
            total as f64 / strings.len() as f64,
            bytes as f64 / strings.len() as f64
        );
    }
    let t = Instant::now();
    let mut greater = 0usize;
    for w in strings.windows(2) {
        if crm_collate::compare(&w[0], &w[1]).unwrap().is_gt() {
            greater += 1;
        }
    }
    let dt = t.elapsed().as_secs_f64();
    println!(
        "compare: {:.0} pairs/s ({greater} of {} pairs greater)",
        (strings.len() - 1) as f64 / dt,
        strings.len() - 1
    );
}
