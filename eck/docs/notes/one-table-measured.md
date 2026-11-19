# One table, measured (WP-043)

> Produced by the one-table writer that `crm-store` had at commit 95e3786948 (unchanged since WP-046); since WP-047 that writer lives on in `crates/crm-bench/src/onetable.rs` (a frozen copy), because `crm-store` itself now writes a table per object.

**D2 as it stands - one table, the key range of an object as the access path - fails its first-page bar by a factor of 22 at 100,000 records (p95 2,240 ms against 100 ms) and by 24 at 1,000,000 (11,983 ms against 500 ms); with a workspace/object index (variant B) it is worse (2,487 ms and 25,947 ms). With one purpose-defined composite index per sort order the same page costs 7.0 ms and 5.4 ms at p95 and passes by a factor of 14 and 93. The one-table design therefore holds only if every ordering and every selective filter a list offers gets an index defined on the shared table; the queries that no b-tree index serves (a substring in `city`, a 60-id `IN` list, a sort whose tie-break runs against the index) fail at both sizes.**

Everything below was measured by `eck/crates/crm-bench`; the numbers are in
`one-table-results-100000.json` and `one-table-results-1000000.json` and are printed by
`crm-bench report`. The bars are the package's, fixed before anything was measured.

## The bars, both sizes

p95 in ms, the best variant of each query (lowest p95) against the package's bars; the last nine rows are query 13. Every variant, the plans and the index costs follow in the two results sections.

| Query | 100,000: best variant | median | p95 | bar | | 1,000,000: best variant | median | p95 | bar | |
|---|---|---|---|---|---|---|---|---|---|---|
| Q1 first page by position asc | C | 4.42 | 7.01 | 100 | pass | C | 3.83 | 5.36 | 500 | pass |
| Q2 first page by createdAt desc, id desc | C | 4.49 | 7.07 | 100 | pass | C | 3.84 | 4.74 | 500 | pass |
| Q2m first page by createdAt desc, id ASC (mixed directions) | C-range | 1609 | 1813 | 100 | **FAIL** | A | 11080 | 11235 | 500 | **FAIL** |
| Q3 first page by name.lastName asc, id asc | C | 4.74 | 7.10 | 100 | pass | C | 5.15 | 7.52 | 500 | pass |
| Q4a page after a (createdAt,id) pair at 10 % | C | 4.49 | 6.25 | 100 | pass | C | 6.02 | 8.53 | 500 | pass |
| Q4b page after a (createdAt,id) pair at 50 % | C | 4.16 | 5.79 | 100 | pass | C | 4.98 | 7.12 | 500 | pass |
| Q4c page after a (createdAt,id) pair at 90 % | C | 4.21 | 5.77 | 100 | pass | C | 4.65 | 6.39 | 500 | pass |
| Q5 status = rare, first page by createdAt | C | 5.35 | 7.28 | 100 | pass | C | 4.01 | 5.57 | 500 | pass |
| Q6 status = commonest, first page by createdAt | C | 5.21 | 7.51 | 100 | pass | C | 4.04 | 6.04 | 500 | pass |
| Q7 city contains substring (any case), first page by position | C | 61.8 | 124 | 100 | **FAIL** | C | 44.8 | 105 | 500 | pass |
| Q7z city contains a substring nothing matches, first page | C-range | 1827 | 2030 | 100 | **FAIL** | A | 14413 | 14659 | 500 | **FAIL** |
| Q8s people of a small company, by position | C | 2.17 | 3.31 | 100 | pass | C | 1.85 | 3.03 | 500 | pass |
| Q8l people of the largest company, first page by position | C | 4.64 | 6.91 | 100 | pass | C | 4.44 | 6.17 | 500 | pass |
| Q9 60 records by key, one statement | C | 5.13 | 7.34 | 100 | pass | A | 4.29 | 5.97 | 500 | pass |
| Q10 60 records by data.id IN list of 60 | C-hint | 421 | 528 | 100 | **FAIL** | C-hint | 2133 | 2751 | 500 | **FAIL** |
| Q11a count not deleted | C | 25.8 | 35.3 | 300 | pass | C | 166 | 196 | 2000 | pass |
| Q11b count not deleted, status = rare | C-hint | 1.82 | 2.67 | 300 | pass | C-hint | 2.99 | 4.18 | 2000 | pass |
| Q11c count not deleted, city contains substring | A | 2243 | 2249 | 300 | **FAIL** | A | 14176 | 15252 | 2000 | **FAIL** |
| Q12 one record by key | C-range | 0.23 | 0.40 | 100 | pass | C | 0.19 | 0.29 | 500 | pass |
| Q1-W2 first page by position, in the second workspace (10,000 people) | C | 5.09 | 6.83 | 100 | pass | C | 3.64 | 5.20 | 500 | pass |
| Q10s 60 records by data.id IN, as two statements of 30 (the planner expands an IN list of at most 32) | C-hint | 9.42 | 12.7 | 100 | pass | C-hint | 7.54 | 10.1 | 500 | pass |
| Q13 create one (no index) | - | 12.7 | 16.2 | 30 | pass | - | 7.08 | 8.94 | 50 | pass |
| Q13 replace one (no index) | - | 12.4 | 15.9 | 30 | pass | - | 7.68 | 10.2 | 50 | pass |
| Q13 60 creates (no index) | - | 48.8 | 57.2 | 200 | pass | - | 29.5 | 35.2 | 300 | pass |
| Q13 create one (all indexes, first pass) | - | 18.8 | 28.7 | 30 | pass | - | 58.3 | 168 | 50 | **FAIL** |
| Q13 replace one (all indexes, first pass) | - | 13.1 | 15.7 | 30 | pass | - | 36.3 | 50.4 | 50 | **FAIL** |
| Q13 60 creates (all indexes, first pass) | - | 69.0 | 117 | 200 | pass | - | 279 | 390 | 300 | **FAIL** |
| Q13 create one (all indexes, repeated) | - | 11.2 | 16.2 | 30 | pass | - | 10.8 | 14.5 | 50 | pass |
| Q13 replace one (all indexes, repeated) | - | 13.2 | 18.0 | 30 | pass | - | 9.09 | 11.6 | 50 | pass |
| Q13 60 creates (all indexes, repeated) | - | 67.6 | 82.6 | 200 | pass | - | 53.3 | 64.3 | 300 | pass |

## The machine and the build

| | |
|---|---|
| CPU | Intel Core i5-10210U, 4 cores / 8 threads, 1.6 GHz base (a laptop part) |
| Memory | 16 GB |
| Disk | Samsung MZVLB512HBJQ, NVMe SSD |
| OS | Windows 11 Pro |
| Build | `cargo build --release` (default release profile), `surrealdb = "=4.0.0"` with `kv-surrealkv`, SurrealKV with `crm-store`'s defaults - no engine memory setting was changed |
| Runtime | Tokio multi-thread, 4 workers with 10 MiB stack (the `crm-store` requirement); the benchmark runs as a task on it |
| Store | `StandaloneStore::open()` on a directory; every number is from a store opened from disk, never from the process that loaded it |

**Noise.** A second worker on the same machine ran debug-mode test suites at times during the 100,000 run. Single outliers in the tables (for example `Q8s` in variant B, p95 12.9 s against a median of 5.3 s; `Q11a` in B, p95 7.0 s against 2.5 s) are probably that, and the write p95 values in particular vary between two identical runs (see "Writes"). Medians are steadier than p95s. Nothing was re-run to make a number look better; the one repeat that exists (writes, with all indexes) is shown next to the first.

## The data set

Deterministic (splitmix64, seed `0x9EC0_0043_0000_0001`; any row can be regenerated from its index). Workspace 1:

- `person`: N rows of 30 keys shaped like Twenty's person (composite `name`, `emails`, `phones`, `linkedinLink`, `createdBy`; `jobTitle`, `city` (null for 10 %), `companyId` (null for 5 %), `position` (a unique float), `createdAt`/`updatedAt` at ten-minute steps over five years so they tie, `deletedAt` null for 97 %, `status` with six values at 45/25/15/9/5/1 %, a number, a boolean, a free JSON field, and more).
- `company`: N / 10 rows. A person's company is drawn skewed (`u^3`): the largest company has 4,390 people at N = 100,000 and 20,377 at N = 1,000,000; most companies have a handful, and the 200 "small" companies used by Q8s have two to six.
- twenty other objects of 1,000 rows each, so the table is mixed (half of them have a `companyId` key; none has `status`, `city` or `name.lastName`).
- a write-benchmark object, written only by query 13, so the measured object does not change while it is measured.

Workspace 2: a copy of 10,000 people under its own object id.

Loaded through `Store::apply`, 1,000 creates per batch (every row has its `created` event, in the same transaction): 100,000 people = 140,000 rows in 70 s = **1992 rows/s**; 0.29 GiB in the store directory afterwards (SurrealKV directory, including its log).

## How the queries were written

All SurrealQL goes through `Store::read` with bindings; the only text that is not fixed is the key-range fragment of `crm_store::key`. The variants:

- **A**: `FROM type::record('crm_record', $start..$end)` - the key range, no index.
- **B**: `FROM crm_record WHERE workspace = $w AND object = $o AND ...` with `DEFINE INDEX ix_ws_obj ON crm_record FIELDS workspace, object`.
- **C-range**: A's statement, with C's indexes defined (does the planner use an index from a key range?).
- **C**: B's statement shape with C's composite indexes defined and **no hint**: what the planner picks by itself.
- **C-hint**: C with `WITH INDEX <name>`, measured for each query whose plain C plan did not scan only the index meant for it.

The indexes are defined through `Store::read` (the store executes what it is given), so `crm-store`'s interface is unchanged; the store's own timeout was raised to six hours for the run so that an index build is not cut off, and reads are bounded by the benchmark's own 300 s.

Each query: 20 warm-up and 200 timed runs, parameters varying where the query has any (Q4 cursors in a 2 % band around 10/50/90 % of the list, Q7 substrings, Q8s companies, Q9/Q10/Q12 keys); the first-page queries Q1-Q3, Q5, Q6 have no parameter and are the same statement 200 times. **A first run that takes more than 0.5 s cuts the count to 30 timed runs with 2 warm-up; one that takes more than 2 s cuts it to 7 with none** (the `runs` figure is in the tables and in the JSON) - a full scan takes seconds and 200 of them would take an hour per query. At 1,000,000 the C-range variant was measured for five queries only (Q1, Q2, Q5, Q8l, Q11a): it is a full scan again and the sample shows the planner ignores the indexes from a key range.

"Not deleted" is `data.deletedAt = NULL` (it matches the stored null; the store keeps every key present). The ordered keys are never null. These forms were chosen by `EXPLAIN` on a 10,000-person store in a debug build (plans, not times, were used from it):

- `ORDER BY data.createdAt DESC, data.id ASC` (the natural tie-break) **cannot** be served by an index scan; the planner scans the index and sorts everything (Q2m, measured). `ORDER BY data.createdAt DESC, data.id DESC` with `data.id` as the index's last column can, and so can `ORDER BY data.name.lastName ASC, data.id ASC`. So Q2 and Q3 use the form whose tie-break runs in the scan's direction; Q2m is the mixed form, kept as a finding.
- Q4 is `createdAt <= $c AND (createdAt < $c OR id < $i)`: the first conjunct becomes a range start of the index scan. The plain `createdAt < $c OR (createdAt = $c AND id < $i)` scans from the top of the index and filters (seen in `EXPLAIN`, not measured at size).
- A `NULL` city makes `string::lowercase(data.city)` an error ("expected string, found NULL"); the filter is `string::contains(string::lowercase(data.city ?? ''), string::lowercase($s))`.
- Q9 is `FROM $keys.map(|$k| type::record('crm_record', $k))`; `WHERE id IN <array of records>` was a table scan in the probe.
- Counts are `SELECT count() AS n ... GROUP ALL`.

Q7's substring list had one entry (`ein`) that no city contains; the 100,000 A, B and C-range numbers of Q7 were taken with it. Those variants scan the whole object whatever the substring, so their timing is unaffected (one run in eight returned no rows); it was replaced with `Koe` before the C variants of Q7 were measured, and those, and everything at 1,000,000, use the new list. `Q7z` is the worst case on purpose: a substring nothing matches (`qq`).

## Results at 100,000 records

### Reads: median / p95 in ms, per variant

Variants: A = key range, no index; B = workspace/object filter with an index on those two; C-range = A's statement with C's indexes defined; C = workspace/object filter with C's indexes, the planner's own choice; C-hint = C with `WITH INDEX`, measured where C's plan did not use the index meant for the query. A dash means not measured. `runs` is the number of timed runs of the best variant.

| Query | A | B | C-range | C | C-hint | best | runs | bar p95 | verdict |
|---|---|---|---|---|---|---|---|---|---|
| Q1 first page by position asc | 1635 / 2240 | 2328 / 2487 | 2033 / 2616 | 4.42 / 7.01 | - | C | 200 | 100 | pass |
| Q2 first page by createdAt desc, id desc | 2038 / 2479 | 2343 / 2449 | 1606 / 1847 | 4.49 / 7.07 | - | C | 200 | 100 | pass |
| Q2m first page by createdAt desc, id ASC (mixed directions) | 1913 / 2294 | 2395 / 2703 | 1609 / 1813 | 2164 / 2772 | - | C-range | 30 | 100 | FAIL |
| Q3 first page by name.lastName asc, id asc | 1694 / 2023 | 2342 / 2426 | 1566 / 1682 | 4.74 / 7.10 | - | C | 200 | 100 | pass |
| Q4a page after a (createdAt,id) pair at 10 % | 1866 / 2285 | 3122 / 3998 | 1655 / 1871 | 4.49 / 6.25 | - | C | 200 | 100 | pass |
| Q4b page after a (createdAt,id) pair at 50 % | 1760 / 2484 | 3117 / 3534 | 1592 / 1846 | 4.16 / 5.79 | - | C | 200 | 100 | pass |
| Q4c page after a (createdAt,id) pair at 90 % | 1493 / 1800 | 2479 / 2798 | 1570 / 1719 | 4.21 / 5.77 | - | C | 200 | 100 | pass |
| Q5 status = rare, first page by createdAt | 1491 / 1763 | 2914 / 3449 | 1534 / 2043 | 5.35 / 7.28 | - | C | 200 | 100 | pass |
| Q6 status = commonest, first page by createdAt | 1587 / 2130 | 2519 / 2895 | 1750 / 1999 | 5.21 / 7.51 | - | C | 200 | 100 | pass |
| Q7 city contains substring (any case), first page by position | 2588 / 3210 | 3136 / 4057 | 2042 / 2324 | 61.8 / 124 | - | C | 200 | 100 | FAIL |
| Q7z city contains a substring nothing matches, first page | 2053 / 2924 | 2905 / 2946 | 1827 / 2030 | 2660 / 2795 | - | C-range | 7 | 100 | FAIL |
| Q8s people of a small company, by position | 1467 / 1859 | 5297 / 12944 | 1475 / 1699 | 2.17 / 3.31 | - | C | 200 | 100 | pass |
| Q8l people of the largest company, first page by position | 1643 / 1899 | 2387 / 3002 | 1466 / 1635 | 4.64 / 6.91 | - | C | 200 | 100 | pass |
| Q9 60 records by key, one statement | 5.98 / 8.35 | 5.86 / 9.45 | 6.12 / 8.63 | 5.13 / 7.34 | - | C | 200 | 100 | pass |
| Q10 60 records by data.id IN list of 60 | 1558 / 2632 | 2457 / 2992 | 1616 / 1854 | 2325 / 2815 | 421 / 528 | C-hint | 30 | 100 | FAIL |
| Q11a count not deleted | 1709 / 1911 | 2464 / 7042 | 1494 / 1729 | 25.8 / 35.3 | - | C | 200 | 300 | pass |
| Q11b count not deleted, status = rare | 1739 / 1946 | 2550 / 2960 | 1473 / 1695 | 1.90 / 2.96 | 1.82 / 2.67 | C-hint | 200 | 300 | pass |
| Q11c count not deleted, city contains substring | 2243 / 2249 | 2262 / 2409 | 1928 / 2553 | 2536 / 2678 | - | A | 7 | 300 | FAIL |
| Q12 one record by key | 0.25 / 0.52 | 0.32 / 0.69 | 0.23 / 0.40 | 0.23 / 0.44 | - | C-range | 200 | 100 | pass |
| Q1-W2 first page by position, in the second workspace (10,000 people) | 180 / 200 | - | - | 5.09 / 6.83 | - | C | 200 | 100 | pass |
| Q10s 60 records by data.id IN, as two statements of 30 (the planner expands an IN list of at most 32) | - | - | - | 140 / 171 | 9.42 / 12.7 | C-hint | 200 | 100 | pass |

### What the planner did

Leaf first, `>` is the data flow. A `Sort` means the ordering was done on rows the scan produced; a scan with no `Sort` after it delivered the order itself.

| Query | variant | plan | returned |
|---|---|---|---|
| Q1 | B | IndexScan(ix_ws_obj) > Filter > Sort > Limit > SelectProject | 60 rows |
| Q2 | B | IndexScan(ix_ws_obj) > Filter > Sort > Limit > SelectProject | 60 rows |
| Q2m | B | IndexScan(ix_ws_obj) > Filter > Sort > Limit > SelectProject | 60 rows |
| Q3 | B | IndexScan(ix_ws_obj) > Filter > Sort > Limit > SelectProject | 60 rows |
| Q4a | B | IndexScan(ix_ws_obj) > Filter > Sort > Limit > SelectProject | 60 rows |
| Q4b | B | IndexScan(ix_ws_obj) > Filter > Sort > Limit > SelectProject | 60 rows |
| Q4c | B | IndexScan(ix_ws_obj) > Filter > Sort > Limit > SelectProject | 60 rows |
| Q5 | B | IndexScan(ix_ws_obj) > Filter > Sort > Limit > SelectProject | 60 rows |
| Q6 | B | IndexScan(ix_ws_obj) > Filter > Sort > Limit > SelectProject | 60 rows |
| Q7 | B | IndexScan(ix_ws_obj) > Filter > Sort > Limit > SelectProject | 60 rows |
| Q7z | B | IndexScan(ix_ws_obj) > Filter > Sort > Limit > SelectProject | 0 rows |
| Q8s | B | IndexScan(ix_ws_obj) > Filter > Sort > Limit > SelectProject | 3 rows |
| Q8l | B | IndexScan(ix_ws_obj) > Filter > Sort > Limit > SelectProject | 60 rows |
| Q9 | B | Values > SelectProject | 60 rows |
| Q10 | B | IndexScan(ix_ws_obj) > Filter > SelectProject | 60 rows |
| Q11a | B | IndexScan(ix_ws_obj) > Filter > Aggregate > SelectProject | count 97012 |
| Q11b | B | IndexScan(ix_ws_obj) > Filter > Aggregate > SelectProject | count 969 |
| Q11c | B | IndexScan(ix_ws_obj) > Filter > Aggregate > SelectProject | count 2953 |
| Q12 | B | Values > SelectProject | 1 rows |
| Q1 | C | IndexScan(ix_pos) > SelectProject | 60 rows |
| Q2 | C | IndexScan(ix_created) > SelectProject | 60 rows |
| Q2m | C | IndexScan(ix_company) > Sort > Limit > SelectProject | 60 rows |
| Q3 | C | IndexScan(ix_last) > SelectProject | 60 rows |
| Q4a | C | IndexScan(ix_created) > Filter > Limit > SelectProject | 60 rows |
| Q4b | C | IndexScan(ix_created) > Filter > Limit > SelectProject | 60 rows |
| Q4c | C | IndexScan(ix_created) > Filter > Limit > SelectProject | 60 rows |
| Q5 | C | IndexScan(ix_status) > SelectProject | 60 rows |
| Q6 | C | IndexScan(ix_status) > SelectProject | 60 rows |
| Q7z | C | IndexScan(ix_pos) > Filter > Limit > SelectProject | 0 rows |
| Q8s | C | IndexScan(ix_company) > SelectProject | 6 rows |
| Q8l | C | IndexScan(ix_company) > SelectProject | 60 rows |
| Q9 | C | Values > SelectProject | 60 rows |
| Q10 | C | IndexScan(ix_company) > Filter > SelectProject | 60 rows |
| Q11a | C | IndexCountScan > SelectProject | count 97012 |
| Q11b | C | IndexCountScan > SelectProject | count 969 |
| Q11c | C | IndexScan(ix_company) > Filter > Aggregate > SelectProject | count 2953 |
| Q12 | C | Values > SelectProject | 1 rows |
| Q10 | C-hint | TableScan > SelectProject | 60 rows |
| Q11b | C-hint | IndexCountScan > SelectProject | count 969 |
| Q7 | C | IndexScan(ix_pos) > Filter > Limit > SelectProject | 60 rows |
| Q10s | C | BitmapIndexScan(ix_company) > BitmapIndexScan(ix_dataid) x30 > BitmapOr > BitmapAnd > BitmapScan > Filter > SelectProject | 60 rows |
| Q10s | C-hint | IndexScan(ix_dataid) x30 > UnionIndexScan > Filter > SelectProject | 60 rows |
| Q1-W2 | C | IndexScan(ix_pos) > SelectProject | 60 rows |

### Writes (query 13), each with its event

| Index state | create one p95 ms | replace one p95 ms | read + replace p95 ms | 60 creates p95 ms | create median | replace median | 60 median |
|---|---|---|---|---|---|---|---|
| no index | 16.2 (pass) | 15.9 (pass) | 16.6 | 57.2 (pass) | 12.7 | 12.4 | 48.8 |
| ix_ws_obj | 16.1 (pass) | 16.8 (pass) | 17.8 | 80.1 (pass) | 12.9 | 13.4 | 56.5 |
| +ix_pos | 28.9 (pass) | 29.6 (pass) | 30.9 | 83.5 (pass) | 17.4 | 16.6 | 58.3 |
| +ix_created | 20.2 (pass) | 18.5 (pass) | 19.2 | 85.0 (pass) | 11.9 | 13.9 | 62.4 |
| +ix_last | 20.8 (pass) | 16.6 (pass) | 17.2 | 95.0 (pass) | 15.1 | 13.1 | 65.5 |
| +ix_status | 34.9 (FAIL) | 27.0 (pass) | 28.1 | 108 (pass) | 19.4 | 19.6 | 71.8 |
| +ix_company | 35.6 (FAIL) | 36.3 (FAIL) | 37.4 | 81.5 (pass) | 19.9 | 20.0 | 45.7 |
| +ix_dataid | 28.7 (pass) | 15.7 (pass) | 16.4 | 117 (pass) | 18.8 | 13.1 | 69.0 |
| all indexes, repeated | 16.2 (pass) | 18.0 (pass) | 19.0 | 82.6 (pass) | 11.2 | 13.2 | 67.6 |

Bars: create or replace one 30 ms, 60 creates 200 ms (p95).

### Indexes

| Index | fields | build s | directory growth MiB |
|---|---|---|---|
| ix_ws_obj | workspace, object | 4.1 | 101 |
| ix_pos | workspace, object, data.deletedAt, data.position | 2.7 | 60 |
| ix_created | workspace, object, data.deletedAt, data.createdAt, data.id | 3.4 | 74 |
| ix_last | workspace, object, data.deletedAt, data.name.lastName, data.id | 3.7 | 76 |
| ix_status | workspace, object, data.deletedAt, data.status, data.createdAt, data.id | 4.2 | 86 |
| ix_company | workspace, object, data.deletedAt, data.companyId, data.position | 4.2 | 82 |
| ix_dataid | data.id, workspace, object | 4.0 | 88 |

### Store directory size

- before the first index: 0.29 GiB
- after everything: 1.10 GiB

**Reading the plans.** In A, B and C-range every query is a scan of the whole object (100,000 rows) followed by a filter and a sort: 1.5-3 s whatever the query - the cost is the object's size, not the query. B is slower than A (an index scan plus one fetch per row instead of one range scan). **The planner does not use a secondary index when the source is a record-id range (C-range = A).** In C the ordered queries (Q1-Q6, Q8) are `IndexScan` with no `Sort`: the index delivers the order and `LIMIT` stops the scan after 60 rows; a page costs 4-7 ms at p95 wherever it is in the list (Q4 at 10, 50 and 90 % are equal). The second workspace costs the first one nothing by construction (its rows are another key range, and in every index another run of entries); Q1 on the 10,000 people of workspace 2 takes 180 ms in A (a scan of 10,000) and 5 ms in C, the same as workspace 1.

**Where the planner served a query badly, and the form that fixed it:**

- *Q2m* (mixed tie-break directions): no index can deliver the order; `IndexScan(ix_company) > Sort` - the planner picked `ix_company` merely because it shares the `(workspace, object, deletedAt)` prefix. 2.8 s p95. The fix is not a hint but the query: a tie-break in the direction of the scan (Q2).
- *Q10* (60 ids in `IN`): plain C mixes `ix_company` and `ix_dataid` in a bitmap AND (2.8 s p95); with `WITH INDEX ix_dataid` it falls back to a table scan with a pushed-down filter (528 ms). **`IN` lists of more than 32 values are not expanded into index lookups** (`MAX_IN_EXPANSION_SIZE = 32` in `surrealdb-core` 4.0.0). Q10s asks the same question as two statements of 30 ids in one call: plain C still picks a bitmap plan (171 ms p95), and `WITH INDEX ix_dataid` gives a `UnionIndexScan` over 30 point lookups per statement: **12.7 ms p95**. The index for this needs `data.id` as its **first** column (`data.id, workspace, object`); with `workspace, object, data.id` the `IN` was not turned into lookups at all. Q9 (fetch by key) needs no index and takes 7 ms.
- *Q11b*: the hint changed nothing (the count-index scan was chosen already).
- Several indexes share the `(workspace, object, deletedAt)` prefix. When one of them matches the `ORDER BY` (Q1-Q6, Q8) the planner picks it; when none does it takes `ix_company` (Q2m, Q10, Q11c). A hint is needed where an index is wanted for a **filter** that the planner would otherwise cover with a prefix-only scan.

**What fails at 100,000 and no form fixed:**

- *Q7* (`city` contains a substring, any case, first page by position): 62 ms median, **124 ms p95 - misses 100 ms**. It scans `ix_pos` in order and filters, so the cost is 60 / selectivity rows (`berg` matches about 3 % of people). *Q7z* (a substring nothing matches) is a full scan, 2.8 s. A b-tree index cannot serve "contains".
- *Q11c* (count with the same substring): 2.2-2.7 s in every variant, against 300 ms.

**Bars at 100,000 (p95, best variant).** Pass: Q1-Q6 (best 5.8-7.5 ms), Q4 at all three depths, Q8s, Q8l, Q9, Q12, Q10s, Q1-W2, and counts Q11a (35 ms) and Q11b (3 ms). **Fail:** Q2m (1.8 s), Q7 (124 ms), Q7z (2.0 s), Q10 as specified with 60 ids (528 ms), Q11c (2.2 s against 300 ms). **The first page in default order (Q1) passes only in C: 7.0 ms; in A 2,240 ms, in B 2,487 ms.**

**Writes (query 13).** Create one, replace one (a read by key, then `Replace` at its revision; the table shows the `Replace` alone and the read plus the replace) and a batch of 60 creates, 200 runs each (5 and 3 untimed first), against bars of 30, 30 and 200 ms at p95. **They pass with no index and with all seven** - in the repeat with all indexes: create 16.2 ms, replace 18.0 ms, 60 creates 82.6 ms p95. In the first pass with indexes the p95 of one create or replace touched 35-36 ms (with `ix_status` and `ix_company`) while the median stayed at 19-20 ms; the repeat with the same indexes gave 16.2 and 18.0 ms, so the 35 ms was not a steady cost of the indexes; whether it came from another process on the machine or from the engine working on a freshly built index (at 1,000,000 the same effect is much larger, see below) was not separated - but it means the 30 ms bar is not met with a wide margin here. What the indexes cost is in the medians: one create 12.7 ms with no index, 18.8 ms (first pass) or 11.2 ms (repeat) with all of them; 60 creates 49 ms -> 69 and 68 ms, about 0.3 ms per row for six indexes.

**Indexes: cost.** `build s` is the time of `DEFINE INDEX` over 140,000 rows (it blocks the statement; the store was otherwise idle). `directory growth` is the growth of the store directory while the statement ran: SurrealKV's log is append-only and is not compacted on demand, so it is the index plus log amplification, an upper bound - the store went from 0.29 GiB after the load to 1.10 GiB after seven index builds and about 111,000 benchmark writes. No finer size of one index was obtained.

**An index defined for one object is an index of the whole table.** `crm_record` holds the rows of every object, and an index has an entry for **every** row of its table: rows of other objects that lack the key are indexed with `NONE` in its place. Checked: `ix_status` holds an entry for each of the 10,000 companies, which have no `status` (`SELECT count() ... WHERE object = <company> AND data.status = NONE WITH INDEX ix_status` is an `IndexCountScan` that returns 9,697, the companies that are not deleted). Consequences: (1) the entries of an object are one contiguous run, because `workspace, object` lead every composite index, so other objects cost a scan nothing; (2) every create, replace and delete of **any** object pays for **every** index of the table - a custom object of ten rows pays the same index maintenance as a person; (3) an index on a key that most objects lack is mostly `NONE` entries: space, not speed; (4) the number of indexes is global - sixty list orderings across objects are sixty indexes on one table.

## Results at 1,000,000 records

Loaded through `Store::apply`, 1,000 creates per batch: 1,000,000 people = 1,130,000 rows in 443 s = **2548 rows/s**; 2.48 GiB in the store directory afterwards (SurrealKV directory, including its log).

### Reads: median / p95 in ms, per variant

Variants: A = key range, no index; B = workspace/object filter with an index on those two; C-range = A's statement with C's indexes defined; C = workspace/object filter with C's indexes, the planner's own choice; C-hint = C with `WITH INDEX`, measured where C's plan did not use the index meant for the query. A dash means not measured. `runs` is the number of timed runs of the best variant.

| Query | A | B | C-range | C | C-hint | best | runs | bar p95 | verdict |
|---|---|---|---|---|---|---|---|---|---|
| Q1 first page by position asc | 11355 / 11983 | 15322 / 25947 | 20368 / 26887 | 3.83 / 5.36 | - | C | 200 | 500 | pass |
| Q2 first page by createdAt desc, id desc | 11215 / 11676 | 15593 / 16003 | 20018 / 32386 | 3.84 / 4.74 | - | C | 200 | 500 | pass |
| Q2m first page by createdAt desc, id ASC (mixed directions) | 11080 / 11235 | 15763 / 19226 | - | 18466 / 22343 | - | A | 7 | 500 | FAIL |
| Q3 first page by name.lastName asc, id asc | 11150 / 12064 | 16174 / 16751 | - | 5.15 / 7.52 | - | C | 200 | 500 | pass |
| Q4a page after a (createdAt,id) pair at 10 % | 12929 / 15456 | 17354 / 18070 | - | 6.02 / 8.53 | - | C | 200 | 500 | pass |
| Q4b page after a (createdAt,id) pair at 50 % | 11860 / 12104 | 16613 / 17258 | - | 4.98 / 7.12 | - | C | 200 | 500 | pass |
| Q4c page after a (createdAt,id) pair at 90 % | 11291 / 11620 | 19706 / 25140 | - | 4.65 / 6.39 | - | C | 200 | 500 | pass |
| Q5 status = rare, first page by createdAt | 11059 / 11383 | 16520 / 20889 | 19292 / 30075 | 4.01 / 5.57 | - | C | 200 | 500 | pass |
| Q6 status = commonest, first page by createdAt | 11330 / 12847 | 16879 / 18002 | - | 4.04 / 6.04 | - | C | 200 | 500 | pass |
| Q7 city contains substring (any case), first page by position | 14075 / 14478 | 19553 / 19924 | - | 44.8 / 105 | - | C | 200 | 500 | pass |
| Q7z city contains a substring nothing matches, first page | 14413 / 14659 | 19558 / 20278 | - | 20534 / 21467 | - | A | 7 | 500 | FAIL |
| Q8s people of a small company, by position | 11496 / 12182 | 15814 / 16168 | - | 1.85 / 3.03 | - | C | 200 | 500 | pass |
| Q8l people of the largest company, first page by position | 10904 / 11247 | 16277 / 16965 | 18344 / 19079 | 4.44 / 6.17 | - | C | 200 | 500 | pass |
| Q9 60 records by key, one statement | 4.29 / 5.97 | 4.69 / 6.79 | - | 4.53 / 6.57 | - | A | 200 | 500 | pass |
| Q10 60 records by data.id IN list of 60 | 11650 / 11930 | 16699 / 17302 | - | 18844 / 19163 | 2133 / 2751 | C-hint | 7 | 500 | FAIL |
| Q11a count not deleted | 10970 / 11442 | 15269 / 15420 | 11352 / 12458 | 166 / 196 | - | C | 200 | 2000 | pass |
| Q11b count not deleted, status = rare | 10986 / 11301 | 15746 / 16190 | - | 3.32 / 4.61 | 2.99 / 4.18 | C-hint | 200 | 2000 | pass |
| Q11c count not deleted, city contains substring | 14176 / 15252 | 19137 / 20176 | - | 21734 / 22656 | - | A | 7 | 2000 | FAIL |
| Q12 one record by key | 0.19 / 0.31 | 0.19 / 0.30 | - | 0.19 / 0.29 | - | C | 200 | 500 | pass |
| Q1-W2 first page by position, in the second workspace (10,000 people) | 114 / 128 | - | - | 3.64 / 5.20 | - | C | 200 | 500 | pass |
| Q10s 60 records by data.id IN, as two statements of 30 (the planner expands an IN list of at most 32) | - | - | - | 1258 / 1451 | 7.54 / 10.1 | C-hint | 200 | 500 | pass |

### What the planner did

Leaf first, `>` is the data flow. A `Sort` means the ordering was done on rows the scan produced; a scan with no `Sort` after it delivered the order itself.

| Query | variant | plan | returned |
|---|---|---|---|
| Q1 | B | IndexScan(ix_ws_obj) > Filter > Sort > Limit > SelectProject | 60 rows |
| Q2 | B | IndexScan(ix_ws_obj) > Filter > Sort > Limit > SelectProject | 60 rows |
| Q2m | B | IndexScan(ix_ws_obj) > Filter > Sort > Limit > SelectProject | 60 rows |
| Q3 | B | IndexScan(ix_ws_obj) > Filter > Sort > Limit > SelectProject | 60 rows |
| Q4a | B | IndexScan(ix_ws_obj) > Filter > Sort > Limit > SelectProject | 60 rows |
| Q4b | B | IndexScan(ix_ws_obj) > Filter > Sort > Limit > SelectProject | 60 rows |
| Q4c | B | IndexScan(ix_ws_obj) > Filter > Sort > Limit > SelectProject | 60 rows |
| Q5 | B | IndexScan(ix_ws_obj) > Filter > Sort > Limit > SelectProject | 60 rows |
| Q6 | B | IndexScan(ix_ws_obj) > Filter > Sort > Limit > SelectProject | 60 rows |
| Q7 | B | IndexScan(ix_ws_obj) > Filter > Sort > Limit > SelectProject | 60 rows |
| Q7z | B | IndexScan(ix_ws_obj) > Filter > Sort > Limit > SelectProject | 0 rows |
| Q8s | B | IndexScan(ix_ws_obj) > Filter > Sort > Limit > SelectProject | 4 rows |
| Q8l | B | IndexScan(ix_ws_obj) > Filter > Sort > Limit > SelectProject | 60 rows |
| Q9 | B | Values > SelectProject | 60 rows |
| Q10 | B | IndexScan(ix_ws_obj) > Filter > SelectProject | 60 rows |
| Q11a | B | IndexScan(ix_ws_obj) > Filter > Aggregate > SelectProject | count 969995 |
| Q11b | B | IndexScan(ix_ws_obj) > Filter > Aggregate > SelectProject | count 9673 |
| Q11c | B | IndexScan(ix_ws_obj) > Filter > Aggregate > SelectProject | count 29526 |
| Q12 | B | Values > SelectProject | 1 rows |
| Q1 | C | IndexScan(ix_pos) > SelectProject | 60 rows |
| Q2 | C | IndexScan(ix_created) > SelectProject | 60 rows |
| Q2m | C | IndexScan(ix_company) > Sort > Limit > SelectProject | 60 rows |
| Q3 | C | IndexScan(ix_last) > SelectProject | 60 rows |
| Q4a | C | IndexScan(ix_created) > Filter > Limit > SelectProject | 60 rows |
| Q4b | C | IndexScan(ix_created) > Filter > Limit > SelectProject | 60 rows |
| Q4c | C | IndexScan(ix_created) > Filter > Limit > SelectProject | 60 rows |
| Q5 | C | IndexScan(ix_status) > SelectProject | 60 rows |
| Q6 | C | IndexScan(ix_status) > SelectProject | 60 rows |
| Q7 | C | IndexScan(ix_pos) > Filter > Limit > SelectProject | 60 rows |
| Q7z | C | IndexScan(ix_pos) > Filter > Limit > SelectProject | 0 rows |
| Q8s | C | IndexScan(ix_company) > SelectProject | 2 rows |
| Q8l | C | IndexScan(ix_company) > SelectProject | 60 rows |
| Q9 | C | Values > SelectProject | 60 rows |
| Q10 | C | IndexScan(ix_company) > Filter > SelectProject | 60 rows |
| Q10s | C | BitmapIndexScan(ix_company) > BitmapIndexScan(ix_dataid) x30 > BitmapOr > BitmapAnd > BitmapScan > Filter > SelectProject | 60 rows |
| Q11a | C | IndexCountScan > SelectProject | count 969995 |
| Q11b | C | IndexCountScan > SelectProject | count 9673 |
| Q11c | C | IndexScan(ix_company) > Filter > Aggregate > SelectProject | count 29526 |
| Q12 | C | Values > SelectProject | 1 rows |
| Q10 | C-hint | TableScan > SelectProject | 60 rows |
| Q10s | C-hint | IndexScan(ix_dataid) x30 > UnionIndexScan > Filter > SelectProject | 60 rows |
| Q11b | C-hint | IndexCountScan > SelectProject | count 9673 |
| Q1-W2 | C | IndexScan(ix_pos) > SelectProject | 60 rows |

### Writes (query 13), each with its event

| Index state | create one p95 ms | replace one p95 ms | read + replace p95 ms | 60 creates p95 ms | create median | replace median | 60 median |
|---|---|---|---|---|---|---|---|
| no index | 8.94 (pass) | 10.2 (pass) | 10.6 | 35.2 (pass) | 7.08 | 7.68 | 29.5 |
| ix_ws_obj | 11.2 (pass) | 11.6 (pass) | 12.0 | 39.4 (pass) | 7.57 | 8.88 | 34.6 |
| +ix_pos | 35.9 (pass) | 33.1 (pass) | 33.7 | 170 (pass) | 24.1 | 25.4 | 122 |
| +ix_created | 101 (FAIL) | 177 (FAIL) | 178 | 127 (pass) | 69.7 | 23.6 | 65.2 |
| +ix_last | 98.3 (FAIL) | 43.6 (pass) | 44.2 | 260 (pass) | 40.0 | 33.8 | 97.6 |
| +ix_status | 69.7 (FAIL) | 59.4 (FAIL) | 60.2 | 321 (FAIL) | 44.9 | 36.1 | 201 |
| +ix_company | 153 (FAIL) | 48.9 (pass) | 49.4 | 335 (FAIL) | 85.0 | 39.6 | 230 |
| +ix_dataid | 168 (FAIL) | 50.4 (FAIL) | 50.8 | 390 (FAIL) | 58.3 | 36.3 | 279 |
| all indexes, repeated | 14.5 (pass) | 11.6 (pass) | 12.0 | 64.3 (pass) | 10.8 | 9.09 | 53.3 |

Bars: create or replace one 50 ms, 60 creates 300 ms (p95).

### Indexes

| Index | fields | build s | directory growth MiB |
|---|---|---|---|
| ix_ws_obj | workspace, object | 24.8 | 804 |
| ix_pos | workspace, object, data.deletedAt, data.position | 22.5 | 566 |
| ix_created | workspace, object, data.deletedAt, data.createdAt, data.id | 27.7 | 840 |
| ix_last | workspace, object, data.deletedAt, data.name.lastName, data.id | 29.7 | 1178 |
| ix_status | workspace, object, data.deletedAt, data.status, data.createdAt, data.id | 33.9 | 471 |
| ix_company | workspace, object, data.deletedAt, data.companyId, data.position | 33.0 | 432 |
| ix_dataid | data.id, workspace, object | 25.7 | 537 |

### Store directory size

- before the first index: 2.48 GiB
- after everything: 5.36 GiB

**What changed from 100,000 to 1,000,000.** The load rate held (2,548 rows/s against 1,992, the earlier run was on a busier machine); the store went to 2.48 GiB. Every full scan is now 11-20 s (variant A, 11 s for any query; 14 s with the substring filter): the cost of a page without an index grows with the object, not with the page. The first page in default order (Q1) is **11,355 ms median, 11,983 ms p95 in A against a bar of 500 ms - a miss by 24 times; 15,322 / 25,947 ms in B; and 3.8 / 5.4 ms in C** - an indexed page costs what it cost at 100,000 (4.4 / 7.0 ms there). All ordered pages in C (Q1-Q6, Q8, Q4 at 10, 50 and 90 %) are 4.7-8.5 ms at p95 at 1,000,000; **the first page in default order passes its bar only with an index, and the index has to exist for that ordering.**

The plans are the same as at 100,000 and the planner's habits too (see above): a record-id range never reaches an index (C-range sampled on five queries: the plan is `Values > Filter > Sort`, a full scan); queries ordered by an indexed key with a tie-break in the scan's direction are served by `IndexScan` with no `Sort`; the mixed-direction tie-break (Q2m) is a full index scan and sort; the 60-id `IN` is not expanded (Q10: 2.1 s median, 2.75 s p95 at best, with the hint, against 500 ms); Q10s with `WITH INDEX ix_dataid` is 10.1 ms p95 - but **without the hint its plan is the bitmap AND with the whole object's prefix and costs 1.45 s at p95 (171 ms at 100,000)**, so at this size the hint is not a nicety. Q9 (60 keys, no index) is 6.0 ms p95.

**Fails at 1,000,000:** Q2m (best 11.2 s p95 - every variant is a full scan and sort; 22 s in C), Q7z (best 14.7 s; 21 s in C, a scan of the whole object through `ix_pos`, a substring nothing matches), Q10 as specified with 60 ids (2.75 s with the hint), Q11c (the count with a substring: 15.3 s best, 22.7 s in C, against 2 s). **Q7, which missed at 100,000 (124 ms against 100 ms), passes at 1,000,000 (105 ms against 500 ms):** the bar is five times higher while the cost, 60 / selectivity rows of an ordered scan, did not grow with the table; it is not a better result, it is a looser bar. Counts: Q11a (`count()` of 970k not-deleted people) is an `IndexCountScan` at 166 ms median / 196 ms p95 against 2 s - it grew with the count (25.8 ms / 35 ms at 100,000) - and Q11b (status = rare) 4.2-4.6 ms.

**Same-scan timings rose between variants** (A 11 s, B 15-16 s, C-range 18-20 s for the same full scan with a sort), and the store directory grew from 2.5 GiB to 3.5 and to 5.4 GiB over those phases while the machine's 16 GB of memory were shared with other processes. The measurement does not separate growth of the store from memory pressure; read A, B and C-range as "all of them scan the object, in 11-20 s", not as a ranking of A over B.

**Writes at 1,000,000 are the weak point of this run.** With no index, and with `ix_ws_obj`, they are well inside the bars (create 8.9-11.2 ms, replace 10.2-11.6 ms, 60 creates 35-39 ms at p95). **Measured directly after each further index build they were not: p95 of one create 35.9 ms after `ix_pos`, 100.7 ms after `ix_created`, 153-168 ms after `ix_company`/`ix_dataid` (bar 50 ms); a replace 177 ms after `ix_created`; 60 creates 321-390 ms from `ix_status` on (bar 300 ms).** The repeat with the same seven indexes, taken after all the read measurements (about an hour later), gave create 14.5 ms, replace 11.6 ms, 60 creates 64.3 ms at p95 - within the bars. The difference is large and its cause is not established: the writes were measured immediately after `DEFINE INDEX` each time, and the engine may be compacting or flushing the new index in the background; nothing in this run isolates that from the cost of the indexes themselves. What can be said: a steady-state write with seven indexes passes at 1,000,000 (median create 10.8 ms against 7.1 ms with none; 60 creates 53 ms against 30 ms), and **writes issued right after an index is created are slow for minutes** - which matters for the service creating indexes at run time (per view field), the model proposed below.

**Indexes: cost at 1,000,000.** `DEFINE INDEX` over 1.25 million entries (every row of the table is indexed, see above) took 22.5-33.9 s each (3-4 s at 100,000: roughly linear), blocking the statement. The store directory grew by 430-1,180 MiB per index while it was built (log amplification included, an upper bound) and ended at 5.36 GiB after the seven builds and about 111,000 benchmark rows, from 2.48 GiB loaded. Disk was never short: about 25 GB were free at the end.

**What could not be measured.** C-range was run for five queries only (Q1, Q2, Q5, Q8l, Q11a) at 1,000,000: the other twenty would each have been another full scan of 11-20 s times seven, with the same plan; its plan on those five is the same as A's. A and the other full scans ran 7 timed runs each (a first run over 2 s), not 200; their p95 over seven runs is close to their maximum. Nothing else was left out.

## The indexes I would define

For the objects of a CRM, per object that is listed by users: one composite index per ordering a view offers - `(workspace, object, data.deletedAt, <sort key>, data.id)`, with `deletedAt` after the object so that "not deleted" is an equality prefix and a count is an `IndexCountScan`; for every filter combined with an ordering, `(workspace, object, deletedAt, <filter key>, <sort key>, id)`; and `(data.id, workspace, object)` for fetch-by-id lists. The seven used here are listed in the "Indexes" tables. Because of the cost above they should be created by the service **per object and per field of a saved view**, not for every field - a design package of its own, not decided here. No form of "contains" has an index; that needs a trigram or full-text index (out of scope) or another store for it.

## How to repeat it

From `eck/`, with `CARGO_BUILD_JOBS=2` (the first release build of the database crate takes tens of minutes):

```
cargo run --release -p crm-bench -- generate --people 100000 --dir <tmp>/d100k
cargo run --release -p crm-bench -- run --dir <tmp>/d100k --out results-100000.json
cargo run --release -p crm-bench -- report results-100000.json     # or no argument: the kept results
```

and the same with `1000000` (about 7 minutes to load, about 2.5 hours to run, 5.4 GiB of disk at the end). `run --resume` continues a cut-off run from its output file; `crm-bench sql --dir <dir> "<statement>"` runs one statement against a store, which is how the forms above were probed. The 100,000 run was made in two passes (the second, with `--resume`, re-measured Q7 and Q10s in C and added Q10s's hint, the second-workspace page in C, and the repeated writes, after the Q7 substring list and the C-hint rule were corrected); the first pass's file is not kept, the measurements it produced and that were not redone are in the kept file unchanged. The generated stores were deleted after the runs: 1.2 GiB (100,000, after the run) and 5.4 GiB (1,000,000).

## What this does not show

- **Cold cache.** Every run is warm (20 warm-up runs, then 200; the store opened before). Nothing here says what the first page costs after a restart or when the working set exceeds memory; SurrealKV's cache settings were left at their defaults.
- **Concurrent readers and writers.** One query at a time. No page was measured while writes were happening, and no write while pages were being read; writes serialise on `crm-store`'s `apply` lock by design.
- **A second node synchronising.** No mesh, no merkle/sync index, no deltas applied; the WMS's synchronised-table list and its change detection are not in this store.
- **Other query shapes.** No filters on several fields at once, no `OR` across fields, no prefix or `LIKE` search, no relation loading (the second query per nesting level), no aggregates other than the three counts, no full-text, no vector search. Page size is 60 throughout.
- **A different data shape.** One object of 30 keys, `deletedAt` 3 %, `status` and `city` drawn from small vocabularies; larger documents (long notes, big JSON), many more keys, or highly selective filters change the numbers. `data` is read back whole in every page, which is what the layer above does.
- **What a replace does to the data.** Writes go to a separate object so the measured object stays unchanged; replaces change `status`, `jobTitle` and `updatedAt`, of which `status` is indexed.
- **The cost of the second workspace to the first,** measured directly: no store without it was built. The statement that it costs nothing is by construction (separate key runs), plus Q1 on workspace 2 behaving like Q1 on workspace 1.
- **Parameters.** Q1-Q3, Q5 and Q6 run one statement 200 times; the OS and the engine may serve repeats from their caches, as a real session does too, but the figure is not a distribution over different queries.
- **Other machines.** A 15 W laptop CPU, with a second process active at times; absolute times are this machine's.
- **Index size.** Only the store-directory growth; no per-index size.
- **Planner stability.** Plans were read from `EXPLAIN` of surrealdb 4.0.0; another version may choose differently, which is why the `WITH INDEX` forms and plans are recorded here.
