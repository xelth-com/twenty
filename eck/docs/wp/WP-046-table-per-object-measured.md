# WP-046  One table against a table per object, measured

Phase: 1    Depends on: WP-043, WP-045    Executor: Sonnet worker

## Objective

Decide ARCHITECTURE D2 on numbers: measure a table per object beside the one
shared table, with the same data, queries and bars as WP-043, and measure
what many indexes cost in each layout.

## Why

WP-043 (`eck/docs/notes/one-table-measured.md`) showed that one table meets
its bars only when each ordering and each selective filter has its own
composite index, and that every such index holds an entry for every row of
every object. A CRM lets a user sort and filter by any field of any object.
The question is no longer "does one table perform" but "which layout can
carry the indexes a CRM needs".

## Read first

- `eck/docs/notes/one-table-measured.md`, `eck/crates/crm-bench/src/`.
- `eck/docs/notes/surrealdb-4-observed.md` - the section "Sessions and
  confinement": `Store::read` now runs in a read-only transaction and
  refuses definitions, so the benchmark needs another door for them.

## Specification

1. **A door for definitions.** `StandaloneStore` gets one method outside the
   `Store` trait, `#[doc(hidden)] pub async fn define(&self, statements: &str)`,
   that runs definition statements on the writing session. `crm-bench` uses
   it for every `DEFINE` / `REMOVE`. The existing `crm-store` tests still
   pass.
2. **Layout D - a table per object.** In the benchmark only (no change to
   the `Store` trait or to `apply`): the same generated data loaded into one
   table per object, named `crm_r_<object id as 32 hex digits>`, record id =
   the record's UUID, the same `data` and `rev` fields. An object's id is
   unique across workspaces, so the workspace is not part of the name or the
   key. Indexes are defined per table: `(data.deletedAt, <key>, data.id)` for
   orderings and filters, and none for lookups by id (the record id is the
   key). Load through the fastest correct path the SDK offers and report the
   rate; say plainly that this path writes no events, and measure separately
   what one event insert adds to a write.
3. **The same queries and bars as WP-043**, at 100,000 and 1,000,000 people,
   layout D without and with its indexes, reported beside WP-043's best
   one-table numbers (variant C). Include the queries that failed in every
   one-table variant: the 60-id lookup in one statement, the substring
   filter and its count, the ordering whose tie-break runs against the scan.
4. **Many indexes.** In both layouts, at 1,000,000: the cost of one create,
   one replace and a batch of 60 creates on `person` with 7, 20 and 50
   indexes defined (on `person`'s keys - generate extra keys if the document
   has too few), and the size on disk. In the one-table layout the 50
   indexes are on the shared table; in layout D they are on `person`'s
   table. Also in both: the cost of a create on a *different, small* object
   while those 50 indexes exist.
5. **Small objects without any index.** A scan-and-sort first page on an
   object of 1,000, 5,000 and 20,000 records in each layout - the size up to
   which no index is needed is part of the design.
6. Writes right after `DEFINE INDEX` were slow in WP-043, cause unknown.
   Measure a write immediately after a build and again after five minutes
   idle, in both layouts, and say what you see.

## Deliverable

`eck/docs/notes/table-per-object-measured.md`, with the result JSON files
beside it; the benchmark's code for layout D and the index sweep; the
`define` method. The first lines of the notes file state, in numbers, which
layout meets which bars and what the index sweep shows. No recommendation
beyond what the numbers say.

## Acceptance

`cargo test -p crm-store` and `-p crm-bench`, `fmt`, `clippy -D warnings` on
both crates, `check-fork-diff.sh`. The 100,000 results are committed before
the 1,000,000 run starts.

## Out of scope

Changing how the store writes (`apply`, the event log, the key). The
synchronisation consequences of a table per object - they are the
supervisor's to weigh once the numbers exist.
