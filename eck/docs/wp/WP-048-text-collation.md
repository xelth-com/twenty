# WP-048  Text order: the reference's collation as a sort key

Phase: 2    Depends on: nothing (a pure crate)    Executor: Sonnet worker; the supervisor reviews the diff

## Objective

A pure Rust function that gives, for any text, a byte string such that
comparing two of those byte strings gives the order in which the reference's
Postgres sorts the two texts. With it, ordering by a text field stops being
refused (18 corpus requests today, and every "sort by name" a user clicks).

This package delivers the function and its proof. Using it in the executor
(where the keys are kept, how `ORDER BY` reads them) is a later package.

## What is known (asked of the reference on 2026-11-19, not assumed)

- The reference's database: Postgres 16 on Debian 13, **glibc 2.41**, every
  database with collation `en_US.utf8`, provider libc. A text column is
  ordered by that collation; Postgres breaks a tie of the collation by the
  bytes of the two strings.
- The collation's definition, copied out of that very container:
  `eck/contract/collation/glibc-2.41/` - `en_US` (its `LC_COLLATE` is
  `copy "iso14651_t1"`), `iso14651_t1` (copies the common file and adds the
  `<HAN>` script), `iso14651_t1_common` (85,612 lines: the collating symbols,
  the weights of every character, the `order_start` sections with their
  directions - `forward`, `backward`, `position`). The files say the FSF
  claims no copyright in the locale data.
- A sample of 20 strings came back from Postgres as: `""`, `10`, `9`, ` a`,
  `-a`, `a`, `A`, `ä`, `a b`, `a-b`, `ab`, `apple`, `b`, `B`, `resume`,
  `Resume`, `résumé`, `Zebra`, `я`, `Я`.

Everything else about how those files turn into an order - what a level is,
how `backward` and `position` act, what happens to a character the table does
not list, to a combining mark, to an ignorable character - is **not** stated
here on purpose. Do not write it from memory and do not take it from any
description: derive it from the files and settle every doubt with the oracle.
You may read the POSIX description of locale definition files and glibc's
documentation; you do not copy glibc's C code.

## The oracle

`sh /c/Users/Dmytro/twenty-crm-wt/tools/pg-collate.sh order < in > out`

- `in`: one string per line, as the hex of its UTF-8 bytes (an empty line is
  the empty string). At most 20,000 lines a call; two seconds between calls.
- `out`: the 1-based line numbers in the order Postgres sorts them; strings
  equal byte for byte keep their input order.
- Postgres text cannot hold U+0000: a set containing it fails. Leave it out.

`pg-collate.sh keys` prints the hex of the C library's `strxfrm` for each
line (through Perl in the same container). It is an aid for seeing weights
level by level, and it is **unverified**: on the sample above its order put
`résumé` in a different place from Postgres's. `order` is the truth. If you
use `keys`, first find out why they disagree, and say so in the notes.

This wrapper is the **only** command you run against the server. No other
`ssh`, no `scp`, nothing else on that host.

## Deliverable

```
eck/crates/crm-collate/                      a new crate, no dependency on the other crm-* crates
  src/lib.rs                                  the API below
  src/...                                     the table reader, the key builder
  data/glibc-2.41-en_US.bin                   the compiled table, committed
  tools/ (or src/bin/)                        the generator: the three source files -> the .bin
eck/contract/collation/golden/*.json          the golden sets, with the generator of their inputs
eck/docs/notes/text-collation.md              what was learnt
```

```rust
/// Which collation the keys reproduce.
pub const COLLATION: &str = "glibc-2.41/en_US.utf8";

/// Bytes whose plain lexicographic comparison is Postgres's order of the
/// texts: the collation first, the text's own bytes on a tie.
pub fn sort_key(text: &str) -> Result<Vec<u8>, NotCovered>;

/// The same order without building keys the caller does not keep.
pub fn compare(a: &str, b: &str) -> Result<std::cmp::Ordering, NotCovered>;

/// A text this build cannot place exactly, with the reason by name.
pub struct NotCovered { pub reason: &'static str, pub at: char }
```

- `sort_key(a) < sort_key(b)` exactly when Postgres puts `a` before `b`, for
  every pair of the golden data. Equal keys only for equal texts.
- `NotCovered` is for a class of characters you could not make exact (and
  for U+0000). The aim is that nothing but U+0000 returns it; whatever does
  is named and counted in the notes. A guess is never returned as a key.
- Runtime dependencies: none. `serde_json` as a dev-dependency for the
  golden tests. The table is read once (`OnceLock`) from `include_bytes!`.
- The committed `.bin` must be what the generator produces from the three
  source files: a test regenerates it and compares.
- Licence of the crate `AGPL-3.0-only` like the others; a `NOTICE` beside
  the source tables quoting their own header.

## Golden data (you produce it with the oracle, then it binds you)

Committed under `eck/contract/collation/golden/`, each file
`{"strings": [...], "order": [...]}` (the order as the oracle gave it), made
by a deterministic, seeded generator that is committed too:

1. **Every character the table gives a weight to**, each as a one-character
   string, plus 5,000 code points it does not list (unassigned, private use,
   supplementary planes), in sets of 20,000.
2. **At least 200,000 generated strings**, lengths 0 to 16, in sets of
   20,000, each set mixing: ASCII letters of both cases, digits, space,
   punctuation and symbols; Latin with diacritics both precomposed and as
   base + combining mark; Greek, Cyrillic, Hebrew, Arabic, Devanagari, Thai,
   CJK, Hangul, emoji; control characters U+0001 to U+001F; code points the
   table does not list. Deliberately include families that differ **only**
   in case, only in accents, only in punctuation, only in spaces (leading,
   inner, trailing), only in an ignorable character, and strings that are
   prefixes of one another.
3. **Real values**: every distinct string value found in the recorded
   answers of `eck/corpus/v2.59.3/*.jsonl` (the format is in
   `eck/corpus/FORMAT.md`), in sets of 20,000.

The Rust test for a set sorts the indices by `(sort_key, index)` and must
get `order` exactly. One test per kind of set; each asserts how many sets
and strings it replayed. A golden file is never edited, filtered or
regenerated to fit the code; a row you believe wrong goes into the notes as
an open question with the pair.

## Acceptance

From `eck/`, always scoped, with your own target directory:

```
export CARGO_TARGET_DIR='C:\Users\Dmytro\twenty-crm-wt\target-048'
cargo test -p crm-collate
cargo fmt -p crm-collate -- --check
cargo clippy -p crm-collate --all-targets -- -D warnings
bash eck/scripts/check-fork-diff.sh
```

- Every golden set replays with no difference, twice.
- **The corpus check**: for every recorded request that orders by a text
  field or a text part of a composite (find them in the corpus by their
  `orderBy` variable), the sequence of that field's values in the recorded
  answer is in order under `compare`, for the direction asked, nulls aside.
  This is the check that Twenty orders a text column by the plain column
  collation and nothing else. Report the count checked and every pair that
  is out of order - do not explain a pair away.
- Speed, release build: keys for the golden strings per second, and the size
  of the table in the binary. No target is set; report the numbers.

## Notes to write (`eck/docs/notes/text-collation.md`)

1. How the order is formed, as you established it: each rule with the oracle
   question that settled it.
2. Golden sets: how many, how many strings, how many pairs differ (none).
3. What returns `NotCovered`, by class and count.
4. The corpus check's result.
5. The `keys` aid: why it disagreed with `order`, if you used it.
6. Speed and size.

## Out of scope

The executor, the store, where keys are kept, indexes. Other collations (the
constant names this one; a second one is a second table, later). Null
placement. `ilike` and search.
