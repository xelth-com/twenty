# WP-047  The store moves to a table per object

Phase: 1    Depends on: WP-030, WP-045, WP-046    Executor: Sonnet worker; the supervisor reviews the diff

## Objective

Change `crm-store` from one shared record table to a table per object, and
give it the two definition operations the layout needs: an object's table,
and an index on it.

## Why

ARCHITECTURE D2, as changed on 2026-11-19 after WP-043 and WP-046: with one
table every index carries every object's rows and the write bars are missed
from twenty indexes on; with a table per object fifty indexes meet them.

## Read first

- `eck/docs/ARCHITECTURE.md` - D2, D6, section 8.
- `eck/docs/wp/WP-030-record-store.md` - the interface as specified; this
  package changes only what is listed below.
- `eck/crates/crm-store/src/` and `tests/` - all of it.
- `eck/docs/notes/surrealdb-4-observed.md`; in
  `eck/docs/notes/table-per-object-measured.md` the index definitions that
  were measured; `eck/crates/crm-bench/src/perobject.rs` - a per-object
  write path that worked, written for the benchmark.
- The SurrealDB sources in the cargo registry (`surrealdb-4.0.0`,
  `surrealdb-core-4.0.0`) for `DEFINE TABLE`, `DEFINE INDEX` (is there a
  concurrent build, and how is its progress read?), and whether definitions
  take part in a transaction.

## Specification

### Rows

- A record lives in the table **`crm_r_<object id as 32 lower-case hex digits>`**,
  under the record id **`<record UUID, lower-case, hyphenated>`**.
- Fields of the row: `workspace` (string), `data` (object), `rev` (int).
  `object` and `rid` are gone - the table says the one, the key the other.
- `crm_event` and `crm_meta` are unchanged (an event still carries
  `workspace`, `object`, `rid`).

### `key.rs`

`RecordKey` keeps its three fields. It gives `table()` (the name above) and
`record_id()`. `object_source(object)` returns the fragment a query puts
after `FROM` for all rows of one object, as text plus bindings. A table name
is built from a `Uuid` and may be written into statement text; find by
running it whether a bound form exists (`type::table($t)` or similar) and
prefer it if it works in `FROM`, in `INSERT INTO`, and with indexes used by
the planner. `KEY_PROJECTION` still yields the bare record UUID.

### The trait gains three methods

```rust
/// Define the object's table if it is not defined. Idempotent, cheap when it exists.
async fn ensure_object(&self, workspace: Uuid, object: Uuid) -> Result<(), StoreError>;

/// Define an index over paths of `data` on the object's table, if not defined. Idempotent.
async fn ensure_index(&self, object: Uuid, index: &IndexSpec) -> Result<IndexState, StoreError>;

/// The indexes of the object's table that this store defined.
async fn indexes(&self, object: Uuid) -> Result<Vec<(IndexSpec, IndexState)>, StoreError>;

pub struct IndexSpec { pub paths: Vec<Vec<String>> }   // each path is under `data`: ["createdAt"], ["name","lastName"]
pub enum IndexState { Ready, Building }
```

- **The only text ever formatted into a statement** is a table name built
  from a `Uuid`, an index name built by this crate (`ix_` + a hex digest of
  the paths), and **path segments that match `^[A-Za-z_][A-Za-z0-9_]{0,62}$`**.
  A path with any other segment, an empty path, an empty list, or more than
  eight paths is `StoreError::Invalid` and nothing is sent to the database.
  Field names come from definitions that users write; this check is the
  boundary, so test it with hostile input.
- The index is over `data.<path>` for each path, in the order given. The
  store does not add or reorder paths; choosing them is the caller's.
- If the engine can build an index without blocking writes, use that and
  report `Building` until it is usable; if it cannot, the call returns when
  the index is built and says `Ready`. Record in the observations file what
  the engine offers and what a query does while an index is building.
- The store keeps no list of its own: `indexes` reads what the database has
  (`INFO FOR TABLE` or the equivalent), and reports only names of its own
  making, mapped back to their paths (store the paths where the name can be
  resolved from, for example in the index's comment).

### `apply`

Unchanged in what it promises (all or nothing across every table the batch
touches, one event per change, revisions, every conflict reported, `seq` in
commit order). Changed in how:

- Before its transaction, `apply` makes sure every table the batch addresses
  is defined (an in-memory set of known tables in front of the idempotent
  definition). Find out by running it whether a definition can take part in
  the transaction; if it cannot, define first, and say so.
- `Create` writes `workspace` from the key. `Replace` and `Remove` on a row
  whose `workspace` differs from the key's are refused as `StoreError::Invalid`
  - an object's id belongs to one workspace, so a mismatch is a caller's bug
  or an attack, not a conflict.
- Statement cost matters (see the observations): a batch touching several
  tables groups its writes per table.

### `read`, `events_after`, opening

`read` keeps its read-only transaction. A `SELECT` from an object whose
table was never defined is an error in this engine: say in the crate
documentation that a caller runs `ensure_object` for every object it knows
when it starts, and test both sides. Opening a store written by the earlier
layout (a `crm_record` table with rows, `schema` 1) is
`StoreError::Unavailable` naming the reason; the new layout is `schema` 2.
There is no migration: nothing but tests and benchmarks ever wrote the old
one.

### `crm-bench`

Must still compile and its tests pass. Its one-table layout can no longer be
produced through `apply`; keep that layout's code only if it stays correct
with its own writer, otherwise remove it and say in
`eck/docs/notes/one-table-measured.md`, in one line at the top, at which
commit those numbers were produced.

## Acceptance

From `eck/`, `CARGO_BUILD_JOBS=2`:

```
cargo test -p crm-store
cargo test -p crm-bench
cargo fmt --all -- --check
cargo clippy -p crm-store -p crm-bench --all-targets -- -D warnings
bash scripts/check-fork-diff.sh
```

Every existing test of `tests/store.rs` and `tests/confinement.rs` is kept,
adapted where the layout shows through, with its assertion unchanged in
meaning. New tests, at least:

| # | Test | Asserts |
|---|---|---|
| 1 | first write defines the table | a create for a new object succeeds without `ensure_object`; a read of that object then works |
| 2 | `ensure_object` | twice in a row succeeds; a read of an ensured, empty object returns `[]`; a read of a never-ensured object is `Statement` |
| 3 | same id in two objects | two rows, in two tables, independent revisions |
| 4 | a batch across three objects | all three written, events in change order with consecutive `seq`; with a conflict in the third, nothing in any table and no event |
| 5 | wrong workspace | `Replace` and `Remove` with another workspace in the key are `Invalid`; the row is unchanged |
| 6 | index | `ensure_index` twice is one index; `indexes` returns its paths; a query ordered by that path shows the index in its `EXPLAIN`; a create afterwards still works |
| 7 | hostile paths | segments `a; REMOVE TABLE crm_meta`, ``a` ``, `a.b`, `a b`, ``, `1a`, a 64-character one, a non-ASCII one, nine paths: each is `Invalid`, and `INFO FOR DB` is unchanged afterwards |
| 8 | reopen | tables, rows and indexes are there after closing and opening a store on disk |
| 9 | old layout refused | a store holding `schema` 1 is `Unavailable` |
| 10 | large batch | 1,000 creates over 10 objects in one batch, under the time the single-table version took |

Add to `eck/docs/notes/surrealdb-4-observed.md` what the tests showed about
definitions inside transactions, bound table names, building indexes, and
reading while an index builds.

## Out of scope

Choosing which indexes an object gets, and when to build them. Dropping an
object's table when the object is deleted. The WMS-side implementation and
anything about synchronisation. The filter and ordering compilers.
