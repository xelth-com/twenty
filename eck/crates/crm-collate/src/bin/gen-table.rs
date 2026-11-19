//! Makes `data/glibc-2.41-en_US.bin` from the three source files.
//!
//! Usage: `cargo run -p crm-collate --bin gen-table [SOURCE_DIR [OUT_FILE]]`
//! (the defaults are the committed sources and the committed table).

use crm_collate::gen::{build_table, Sources};
use std::path::PathBuf;

fn main() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let mut args = std::env::args().skip(1);
    let dir = args
        .next()
        .map(PathBuf::from)
        .unwrap_or_else(|| root.join("../../contract/collation/glibc-2.41"));
    let out = args
        .next()
        .map(PathBuf::from)
        .unwrap_or_else(|| root.join("data/glibc-2.41-en_US.bin"));
    let read = |name: &str| {
        std::fs::read_to_string(dir.join(name)).unwrap_or_else(|e| panic!("{name}: {e}"))
    };
    let (en_us, t1, common) = (
        read("en_US"),
        read("iso14651_t1"),
        read("iso14651_t1_common"),
    );
    let table = build_table(&Sources {
        en_us: &en_us,
        iso14651_t1: &t1,
        iso14651_t1_common: &common,
    })
    .unwrap_or_else(|e| panic!("cannot compile the sources: {e}"));
    let bytes = table.encode();
    std::fs::write(&out, &bytes).unwrap_or_else(|e| panic!("{}: {e}", out.display()));
    println!(
        "{}: {} bytes, {} characters, {} collating elements",
        out.display(),
        bytes.len(),
        table.chars.len(),
        table.contractions.len()
    );
}
