# WP-043  One table, measured

Phase: 1    Depends on: WP-030    Executor: stronger worker

## Objective

Find out, by measuring, whether one `crm_record` table with nested documents
answers a CRM's everyday queries fast enough at 100,000 and at 1,000,000
records of one object - and which access path and which indexes make it so.

## Why now

ARCHITECTURE D2 puts every record of every object into one table. Nothing in
phase 2 has been built on that yet. If it does not perform, D2 is what
changes, and this is the cheapest moment to learn it.

**The bars are set here, before anything is measured**, so that the result
cannot be argued into a pass:

| | 100,000 records of the object | 1,000,000 |
|---|---|---|
| a page of 60 (any read below), 95th percentile | 100 ms | 500 ms |
| a filtered count | 300 ms | 2 s |
| one create or one replace, with its event, 95th percentile | 30 ms | 50 ms |
| a batch of 60 creates | 200 ms | 300 ms |

A page slower than the bar on the path the user sees most - the first page
of a list in its default order - is a failure of D2 as it stands, whatever
the other numbers say.

## Read first

- `eck/docs/ARCHITECTURE.md` - D2, section 8.
- `eck/docs/wp/WP-030-record-store.md`, `eck/crates/crm-store/src/`,
  `eck/docs/notes/surrealdb-4-observed.md`.
- `eck/contract/v2.59.3/field-types/` if present - real record shapes.
- The SurrealDB sources in the cargo registry, for index definitions and
  `EXPLAIN`.

## Deliverable

```
eck/crates/crm-bench/Cargo.toml
eck/crates/crm-bench/src/main.rs          generate | run | report
eck/crates/crm-bench/src/generate.rs      the data set
eck/crates/crm-bench/src/queries.rs       the queries, each in every variant measured
eck/docs/notes/one-table-measured.md      the result
```

## The data set

One workspace. Deterministic (a seeded generator; the same seed gives the
same rows).

- `person`: N records (N = 100,000, then 1,000,000). About thirty keys shaped
  like Twenty's person: a composite name, composite emails and phones, a job
  title, a city, `companyId`, `position` (a float, unique), `createdAt` and
  `updatedAt` (fixed-width UTC strings spread over five years, with ties),
  `deletedAt` (null for 97 %), a select field with six values of unequal
  frequency, a number, a boolean, a free JSON field.
- `company`: N / 10 records; each person refers to one, unevenly (a few
  companies with thousands of people, most with a handful).
- twenty other objects with 1,000 records each, so that the table is mixed
  and the measured object is not alone in it.
- a second workspace holding a copy of 10,000 people, to show that it costs
  the first one nothing.

Loaded through `Store::apply` in batches, so that every row has its event.
Report the loading time and the size on disk.

## The queries

Each is run 200 times with varying parameters after 20 warm-up runs, against
a store opened from disk with `open()`, in a **release** build. Report the
median, the 95th percentile and the maximum, and the `EXPLAIN` of one run.

| # | Query |
|---|---|
| 1 | first page: 60 people, not deleted, by `position` ascending |
| 2 | first page by `createdAt` descending, ties broken by `id` |
| 3 | first page by `name.lastName` ascending (a nested key) |
| 4 | a page deep in the list: the 60 after a given (`createdAt`, `id`) pair, at 10 %, 50 % and 90 % of the list |
| 5 | filter: select field equals a rare value, first page by `createdAt` |
| 6 | filter: select field equals the commonest value, first page by `createdAt` |
| 7 | filter: `city` contains a substring, case-insensitive, first page |
| 8 | the people of one company (`companyId` equals), for a small and for the largest company |
| 9 | 60 records fetched by their keys in one statement |
| 10 | 60 records fetched by a filter on `data.id` in a list of 60 |
| 11 | count of people not deleted; count with filter 5; count with filter 7 |
| 12 | one record by key |
| 13 | create one; replace one (read, then `Replace` at its revision); a batch of 60 creates |

## The variants

For every read query, measure at least:

- **A** - the key range of the object, no index;
- **B** - a filter on the `workspace` and `object` fields with an index on
  them, instead of the key range;
- **C** - A plus indexes that fit the query (on `data.createdAt`,
  `data.position`, `data.companyId`, the select field - singly or combined
  with `workspace` and `object`; your judgement, guided by `EXPLAIN`).

For C, report what each index costs: time to build it at N, size on disk, and
what it adds to the three writes of query 13. An index that one object needs
is defined on a table every object shares - say what that means for records
of other objects that lack the key.

State for each query which variant the planner actually used. A query that
ignores an index it should use is a finding, with the form that made it use
it if you find one.

## The result

`eck/docs/notes/one-table-measured.md`: the machine (CPU, memory, disk type);
the build; the table of numbers per query and variant at both sizes; the bars
above with pass or fail beside each; the indexes you would define and what
they cost; and a section "What this does not show" - cold cache, concurrent
readers and writers, a second node synchronising, anything else you know the
numbers leave out.

Do not soften a failure. If the first page in default order misses its bar
in every variant, say so in the first line.

## Running it

A release build of the database crate is long and takes several gigabytes of
memory: `CARGO_BUILD_JOBS=2`. The 1,000,000 run needs several gigabytes of
disk in a temporary directory; remove it afterwards and say how much it was.
If the development machine cannot do the 1,000,000 run, report the 100,000
run and what stopped the larger one - do not move the run to another machine
yourself.

## Acceptance

`cargo run --release -p crm-bench -- generate --people 100000 --dir <tmp>`
then `... run --dir <tmp>` then `... report` produce the numbers in the notes
file; the same for 1,000,000; `fmt`, `clippy -D warnings`,
`check-fork-diff.sh`.

## Out of scope

Changing `crm-store`'s interface. Full-text and vector search. Tuning the
storage engine's memory settings beyond noting what they are. Comparing with
Postgres.
