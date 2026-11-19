//! Sort keys that reproduce the order Postgres gives text under glibc 2.41's `en_US.utf8`
//! collation, the collation of every database of the reference system.
//!
//! [`sort_key`] turns a text into bytes whose plain lexicographic comparison is the order
//! in which Postgres sorts the texts: the collation first, the text's own bytes on a tie
//! (Postgres breaks a tie of the collation by the bytes of the two strings).
//!
//! The collation is *not* the Unicode Collation Algorithm and not what the files'
//! description suggests at a first reading: the rules were found by asking the reference
//! (see `eck/docs/notes/text-collation.md`) and are proved by the golden sets under
//! `eck/contract/collation/golden/`. The weights come from the compiled table
//! `data/glibc-2.41-en_US.bin`, which [`gen`] makes from the three source files in
//! `eck/contract/collation/glibc-2.41/`.
//!
//! No runtime dependency; the table is read once from the bytes of the binary.

pub mod gen;
mod key;
pub mod table;

use std::cmp::Ordering;
use std::sync::OnceLock;

/// Which collation the keys reproduce.
pub const COLLATION: &str = "glibc-2.41/en_US.utf8";

/// The compiled table, as committed.
pub const TABLE_BYTES: &[u8] = include_bytes!("../data/glibc-2.41-en_US.bin");

/// A text this build cannot place exactly, with the reason by name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NotCovered {
    pub reason: &'static str,
    pub at: char,
}

impl std::fmt::Display for NotCovered {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "text not covered by {COLLATION}: {} (U+{:04X})",
            self.reason, self.at as u32
        )
    }
}

impl std::error::Error for NotCovered {}

fn loaded() -> &'static key::Loaded {
    static LOADED: OnceLock<key::Loaded> = OnceLock::new();
    LOADED.get_or_init(|| {
        let table = table::Table::decode(TABLE_BYTES).expect("the committed collation table");
        key::Loaded::new(table)
    })
}

/// Bytes whose plain lexicographic comparison is Postgres's order of the texts: the
/// collation first, the text's own bytes on a tie.
pub fn sort_key(text: &str) -> Result<Vec<u8>, NotCovered> {
    let mut out = Vec::with_capacity(text.len() * 3 + 8);
    key::build(loaded(), text, &mut out)?;
    Ok(out)
}

/// The same order without building keys the caller does not keep.
pub fn compare(a: &str, b: &str) -> Result<Ordering, NotCovered> {
    thread_local! {
        static BUFS: std::cell::RefCell<(Vec<u8>, Vec<u8>)> = const { std::cell::RefCell::new((Vec::new(), Vec::new())) };
    }
    BUFS.with(|cell| {
        let mut bufs = cell.borrow_mut();
        let (ka, kb) = &mut *bufs;
        ka.clear();
        kb.clear();
        key::build(loaded(), a, ka)?;
        key::build(loaded(), b, kb)?;
        Ok((*ka).cmp(kb))
    })
}
