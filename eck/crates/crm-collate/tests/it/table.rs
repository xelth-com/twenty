//! The committed table is what the generator makes from the three source files.

use crm_collate::gen::{build_table, Sources};
use crm_collate::table::Table;
use crm_collate::TABLE_BYTES;
use std::path::PathBuf;

fn sources_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../contract/collation/glibc-2.41")
}

fn generated() -> Table {
    let read = |n: &str| std::fs::read_to_string(sources_dir().join(n)).unwrap();
    let (a, b, c) = (
        read("en_US"),
        read("iso14651_t1"),
        read("iso14651_t1_common"),
    );
    build_table(&Sources {
        en_us: &a,
        iso14651_t1: &b,
        iso14651_t1_common: &c,
    })
    .unwrap()
}

#[test]
fn the_committed_table_is_what_the_generator_makes() {
    // regenerate and compare byte for byte
    assert!(
        generated().encode() == TABLE_BYTES,
        "the committed table differs: run `cargo run -p crm-collate --bin gen-table`"
    );
}

#[test]
fn the_binary_form_round_trips() {
    let t = generated();
    assert_eq!(Table::decode(&t.encode()).unwrap(), t);
    assert_eq!(Table::decode(TABLE_BYTES).unwrap(), t);
}

#[test]
fn bad_bytes_are_refused() {
    assert!(Table::decode(b"").is_err());
    assert!(Table::decode(b"CRMCOL\x01\n").is_err());
    assert!(Table::decode(&TABLE_BYTES[..TABLE_BYTES.len() - 1]).is_err());
    let mut extra = TABLE_BYTES.to_vec();
    extra.push(0);
    assert!(Table::decode(&extra).is_err());
}

#[test]
fn what_the_table_holds() {
    let t = generated();
    assert_eq!(t.chars.len(), 50_711);
    assert_eq!(t.contractions.len(), 868);
    // the level-4 weight an unlisted byte carries is that of U+0001
    assert_eq!(t.unlisted, t.entry_of(1).unwrap().weights[3][0]);
    // the ideographs have a level-1 weight only
    let han = t.entry_of(0x4E2D).unwrap();
    assert!(!han.weights[0].is_empty() && han.weights[1..].iter().all(|w| w.is_empty()));
    // the space is ignorable at levels 1 to 3 and read backward at level 2
    let sp = t.entry_of(0x20).unwrap();
    assert!(
        sp.backward && sp.weights[..3].iter().all(|w| w.is_empty()) && sp.weights[3].len() == 1
    );
    // a letter is read forward
    assert!(!t.entry_of('a' as u32).unwrap().backward);
}
