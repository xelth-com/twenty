# One table against a table per object, measured (WP-046)

**State of this file: the 100,000-person results are in; the 1,000,000 results and the index sweep follow in the next commit.**

**At 100,000 people, without an index a table per object scans the table for every list query: 0.15-1.3 s median (p95 up to 1.4 s) against a bar of 100 ms, so all of them fail, as they do in the one table (1.5-2.6 s median there, variant A). With its five indexes a table per object meets the bar for Q1-Q6, Q7, Q8s, Q8l, Q9, Q11a, Q11b and Q12 (p95 1.9-87 ms) and misses it for the queries no b-tree index serves (Q2m, Q7z, Q10, Q11c). The one table with its indexes does the same except Q7, which it misses by 24 ms (124 ms p95 against 100 ms; layout D 87 ms).** A table per object needs an index per table: the second workspace's 10,000-person table, which has none, takes 108 ms p95 for a first page.

Everything below was measured by `eck/crates/crm-bench`; the numbers are in the `table-per-object-*.json` files beside this one and in `one-table-results-*.json` (WP-043, `one-table-measured.md`). The bars are WP-043's, unchanged.

**A correction to WP-043's notes.** They speak of "all seven indexes" in the state `all indexes, repeated`. Seven indexes were *built* in that run, but `ix_ws_obj` (variant B's) was removed before variant C's six were built; the write measurements `+ix_dataid` and `all indexes, repeated` ran with **six** indexes on the shared table, not seven. The WP-043 write numbers are for six; this package's sweep is the first with seven, twenty and fifty.

## The two layouts, and what was done to them

- **One table (WP-043).** `crm_record`, key `<workspace>/<object>/<id>`, indexes `(workspace, object, data.deletedAt, <key>[, data.id])` and `(data.id, workspace, object)`. The one-table read numbers are WP-043's own (variant C, or C-hint where the plan did not use its index), not re-measured; the sweep and the small-object test were run on freshly generated stores.
- **Layout D (this package, in the benchmark only).** One table per object, `crm_r_<object id as 32 hex digits>`, record id = the record's UUID, a row is `{id, data, rev}` and nothing else (the workspace is neither in the name nor in the key). 23 tables (person, company, twenty other objects, the second workspace's person, and the objects of the size test). Indexes per table: `(data.deletedAt, <key>[, data.id])` - the same five orderings and filters as variant C without the `workspace, object` prefix (`ix_pos`, `ix_created`, `ix_last`, `ix_status`, `ix_company`), and **no** index for lookups by id: the record id is the key. The `person` table has the indexes; the other tables (company, the small objects, the second workspace's people) have none unless a test says so.
- **The path of layout D is not `Store::apply`.** `crm-store` has no door for it and gets none. Layout D lives in its own store directory, opened by the benchmark through the SDK (`perobject.rs`); `Store::read`'s read-only transaction and JSON conversion are reproduced in it, so a query costs the same envelope in both layouts. The load is the SDK's bulk path, `INSERT INTO <table> $rows RETURN NONE`, a statement per batch, with the rows' record ids and no `FOR` loop. **That path writes no events.** Writes in layout D (`apply_on`) have the shape of `apply` - read the addressed rows and the sequence, write the rows, the events and the sequence, read them back, in one transaction - with or without the events, so that the event's cost can be seen; without the events the sequence statements and their read-backs are left out as well. It does no conflict handling beyond the revision check, and it is the benchmark's own code, not the store's: its numbers are an honest cost of that shape of write on that engine, not of `crm-store`.
- **The sweep** (`crm-bench sweep`): on `person`, with 0, 7, 20 and 50 indexes defined one after another; after each step one create, one replace (read, then replace at its revision) and a batch of 60 creates, 200 runs each, plus a create on a small other object (a 1,000-record object that has no key the indexes are on, in the one table by `apply`, in layout D into its own table); the first round runs right after the last `DEFINE INDEX` returned, the second after an idle period of 300 seconds. The first seven indexes are the layout's own (six in the one table, five in layout D, then extra ones to reach seven); the others are `(deletedAt, key, id)` or `(deletedAt, key, createdAt)` on keys of `person` (the document has thirty keys, enough for fifty indexes of two shapes; constant or nearly constant keys are among them, because the cost of an index on a write does not depend on what the key means). Writes go into `person` itself in both layouts, so that they hit the table that carries the indexes (WP-043 wrote into a separate object, which would here have hidden the cost in layout D).
- **Machine, build:** as in `one-table-measured.md` - Intel Core i5-10210U (4 cores, 8 threads, a laptop part), 16 GB, NVMe SSD, Windows 11 Pro, `cargo build --release`, SurrealDB 4.0.0 with SurrealKV at defaults. Another process (a build in a different directory) may take CPU at times; where a run looked disturbed it is said below.

## Results at 100,000 people

p95 against WP-043's bars (100 ms a page, 300 ms a count). `D, with index` is the better of the planner's own plan and the hinted one.

| Query | one table, best of C / C-hint: median / p95 | table per object, no index | table per object, with index | bar p95 | one table | D, no index | D, with index |
|---|---|---|---|---|---|---|---|
| Q1 first page by position asc | 4.42 / 7.01 | 973 / 1051 | 3.92 / 5.45 | 100 | pass | **FAIL** | pass |
| Q2 first page by createdAt desc, id desc | 4.49 / 7.07 | 1059 / 1262 | 3.72 / 5.17 | 100 | pass | **FAIL** | pass |
| Q2m first page by createdAt desc, id ASC (mixed directions) | 2164 / 2772 | 1052 / 1148 | 2005 / 2166 | 100 | **FAIL** | **FAIL** | **FAIL** |
| Q3 first page by name.lastName asc, id asc | 4.74 / 7.10 | 1048 / 1229 | 3.32 / 4.79 | 100 | pass | **FAIL** | pass |
| Q4a page after a (createdAt,id) pair at 10 % | 4.49 / 6.25 | 1105 / 1205 | 3.97 / 5.69 | 100 | pass | **FAIL** | pass |
| Q4b page after a (createdAt,id) pair at 50 % | 4.16 / 5.79 | 664 / 698 | 3.99 / 5.63 | 100 | pass | **FAIL** | pass |
| Q4c page after a (createdAt,id) pair at 90 % | 4.21 / 5.77 | 236 / 276 | 4.16 / 5.64 | 100 | pass | **FAIL** | pass |
| Q5 status = rare, first page by createdAt | 5.35 / 7.28 | 156 / 174 | 3.83 / 5.15 | 100 | pass | **FAIL** | pass |
| Q6 status = commonest, first page by createdAt | 5.21 / 7.51 | 567 / 632 | 3.89 / 5.25 | 100 | pass | **FAIL** | pass |
| Q7 city contains substring (any case), first page by position | 61.8 / 124 | 1279 / 1401 | 41.6 / 87.1 | 100 | **FAIL** | **FAIL** | pass |
| Q7z city contains a substring nothing matches, first page | 2660 / 2795 | 1285 / 1597 | 2401 / 2596 | 100 | **FAIL** | **FAIL** | **FAIL** |
| Q8s people of a small company, by position | 2.17 / 3.31 | 126 / 146 | 1.39 / 1.92 | 100 | pass | **FAIL** | pass |
| Q8l people of the largest company, first page by position | 4.64 / 6.91 | 174 / 193 | 3.52 / 5.03 | 100 | pass | **FAIL** | pass |
| Q9 60 records by key, one statement | 5.13 / 7.34 | 4.16 / 6.22 | 4.28 / 5.84 | 100 | pass | pass | pass |
| Q10 60 records by data.id IN list of 60 | 421 / 528 | 122 / 141 | 144 / 177 | 100 | **FAIL** | **FAIL** | **FAIL** |
| Q11a count not deleted | 25.8 / 35.3 | 953 / 1026 | 46.0 / 50.2 | 300 | pass | **FAIL** | pass |
| Q11b count not deleted, status = rare | 1.82 / 2.67 | 152 / 173 | 1.36 / 2.27 | 300 | pass | pass | pass |
| Q11c count not deleted, city contains substring | 2536 / 2678 | 1272 / 1450 | 2283 / 2457 | 300 | **FAIL** | **FAIL** | **FAIL** |
| Q12 one record by key | 0.23 / 0.44 | 0.23 / 0.33 | 0.23 / 0.37 | 100 | pass | pass | pass |
| Q1-W2 first page by position, in the second workspace (10,000 people) (D: its table has no index) | 5.09 / 6.83 | 103 / 111 | 99.0 / 108 | 100 | pass | **FAIL** | **FAIL** |
| Q10s 60 records by data.id IN, as two statements of 30 (the planner expands an IN list of at most 32) | 9.42 / 12.7 | - | - | 100 | pass | - | - |

Writes at 100,000 (one table = WP-043's, six indexes; layout D = the sweep's shape of write on `person`, five indexes):

| Write (p95 ms, median in brackets) | one table, all indexes (WP-043, repeated) | one table, no index | D, no index (with events) | D, no index, no events | D, 5 indexes (repeated) | D, 5 indexes, no events | bar |
|---|---|---|---|---|---|---|---|
| create one | 16.2 (11.2) | 16.2 (12.7) | 8.99 (6.78) | 6.46 (4.04) | 10.9 (8.40) | 7.61 (5.15) | 30 |
| replace one | 18.0 (13.2) | 15.9 (12.4) | 10.8 (7.04) | 5.36 (4.08) | 11.3 (7.98) | 6.75 (4.49) | 30 |
| 60 creates | 82.6 (67.6) | 57.2 (48.8) | 36.1 (28.2) | 14.6 (11.0) | 46.7 (39.9) | 28.0 (22.7) | 200 |

**Reading the 100,000 results.**

- *No index.* A table per object is a table scan with a sort or a filter: the first page by position takes 973 ms median (1,051 ms p95), the page after a cursor at 90 % of the list 236 ms (the scan stops earlier, the cursor is a range filter on the scanned rows), a count of the not-deleted rows 953 ms. The one table's key range took 1.5-2.6 s for the same queries in WP-043 (variant A) - a table per object is about 1.5-2 times faster per row scanned, 10 rather than 16 microseconds. That comparison is across two runs, one of them under a noisier machine; the layout's scan cost per row is not the point of this package, the point is that **neither layout meets any list bar without an index**.
- *With indexes.* With `person`'s five indexes every ordered page is `IndexScan` with no `Sort` (the plans are in "Layout D in full"): 4-6 ms p95 for Q1-Q6, Q8s and Q8l, the same as the one table's 6-8 ms. The count of not-deleted rows is an `IndexCountScan` (46 ms median against 26 ms in the one table; the difference was not investigated). Q7 passes (87 ms p95) where the one table's 124 ms did not; both scan `ix_pos` in order and filter, which makes the cost 60 / selectivity rows, so the 24 ms difference is the per-entry cost of the two layouts' index scans.
- *What a table per object does not change.* The queries that failed in every one-table variant fail in layout D too, with or without indexes: Q2m (a tie-break running against the scan; the plan is `IndexScan(ix_company) > Sort`, the same arbitrary index of the same prefix), Q7z (a substring nothing matches: the whole table through the index), Q11c (the count with a substring), and Q10 (60 ids in one `IN`): in layout D, where the table has no `data.id` index, the plan is a `TableScan` with the filter pushed into it - 122 ms median, 141 ms p95, against the one table's 421 / 528 ms with its hint - still above 100 ms. **The record id is the key in layout D, so the 60-id lookup the layer above would issue is Q9 (`FROM $ids.map(|$k| type::record(...))`): 4.2 ms median, 6.2 ms p95** - the same as in the one table (5.1 / 7.3 ms). In D no hint was needed for any query that has an index (`D-hint` was measured only for Q11b and changed nothing).
- *An unindexed table.* The second workspace's `person` table (10,000 rows) has no index in layout D: Q1 on it takes 103 ms median, 111 ms p95 (99 / 108 ms after the other table's indexes were defined - the indexes of `person` do not touch it). In the one table the same page costs 5.1 ms, because the shared indexes cover every workspace's rows. That is the price of layout D stated in one line: **each table needs its own indexes, and the number of tables is the number of objects times workspaces** (23 tables in this data set; a Twenty workspace has some thirty standard objects and its users' own).
- *Writes.* In layout D (events included) a create is 6.8 ms median and 9.0 ms p95 with no index, a replace 7.0 / 10.8 ms, a batch of 60 28 / 36 ms; with five indexes 8.4 / 10.9, 8.0 / 11.3 and 40 / 47 ms. **The event costs 2.7 ms of a create with no index (6.8 against 4.0 ms median; 3.3 ms with five indexes), 3.0 ms of a replace and about 17 ms of a batch of 60 (28 against 11 ms), about 0.29 ms per event row;** it is a second insert into the event table plus the sequence update and their read-backs. The one table's `apply` always writes them. The one-table figures in the writes table are WP-043's (six indexes, into a separate object, on a busier machine: its create median with no index was 12.7 ms against layout D's 6.8) and are **not** a like-for-like comparison with layout D's; the like-for-like one is the sweep at 1,000,000, which runs both layouts through the same code, on `person`, on a quiet machine.
- *Right after an index build.* At 100,000 a write right after the last build took 11.8 ms p95 (create), 12.8 (replace), 45 ms (60 creates), and 10.9, 11.3, 47 ms in the repeat later: nothing visible at this size (WP-043's one-table writes at 100,000 had a p95 of 35 ms after two of the builds that was gone in the repeat; the large effect was at 1,000,000).
- *Loading.* Layout D loaded 140,000 rows in 16 s - **8,773 rows/s with a batch of 5,000 rows per `INSERT`, 8,581 with 1,000** (the larger batch was used) - and no events, 0.13 GiB; the one table loaded the same rows through `Store::apply` at 2,000-2,900 rows/s with an event for every row, 0.29 GiB. The ratio is about 3-4, of which the events are most (a create costs 2.7 ms more with its event); the load numbers are therefore not a comparison of the layouts but of the two paths.

**Small objects (no index).** In layout D a first page by scan and sort of an object of 1,000 records takes 14 ms median / 22 ms p95, 2,000: 22 / 25, 5,000: 52 / 57, 10,000: 100 / 106, 20,000: 204 / 221 ms; in the one table (a range of the 100,000-person table) 17 / 24, 25 / 28, 57 / 79, 116 / 159, 227 / 302 ms. At the 100 ms bar of this size, **no index is needed up to about 5,000 records in either layout (D: 57 ms p95; one table: 79 ms p95) and up to somewhat under 10,000 in layout D (106 ms at 10,000), about 6,000 in the one table** (a linear fit through 5,000 and 10,000 gives about 9,400 and 6,300). The bar at 1,000,000 is 500 ms; the sizes there are read from the 1,000,000 runs below. The scan cost does not depend on the size of the *table* in either layout in this test (the one-table object is a key range): it is 10-16 microseconds a record.

### Layout D at 100,000 in full

### Reads: median / p95 in ms, per variant

Variants: A = key range, no index; B = workspace/object filter with an index on those two; C-range = A's statement with C's indexes defined; C = workspace/object filter with C's indexes, the planner's own choice; C-hint = C with `WITH INDEX`, measured where C's plan did not use the index meant for the query; D = a table per object, no index; D-ix = layout D with its indexes, the planner's own choice; D-hint = D-ix with `WITH INDEX` where its plan did not use the index meant for the query. A dash means not measured. `runs` is the number of timed runs of the best variant.

| Query | D | D-ix | D-hint | best | runs | bar p95 | verdict |
|---|---|---|---|---|---|---|---|
| Q1 first page by position asc | 973 / 1051 | 3.92 / 5.45 | - | D-ix | 200 | 100 | pass |
| Q2 first page by createdAt desc, id desc | 1059 / 1262 | 3.72 / 5.17 | - | D-ix | 200 | 100 | pass |
| Q2m first page by createdAt desc, id ASC (mixed directions) | 1052 / 1148 | 2005 / 2166 | - | D | 30 | 100 | FAIL |
| Q3 first page by name.lastName asc, id asc | 1048 / 1229 | 3.32 / 4.79 | - | D-ix | 200 | 100 | pass |
| Q4a page after a (createdAt,id) pair at 10 % | 1105 / 1205 | 3.97 / 5.69 | - | D-ix | 200 | 100 | pass |
| Q4b page after a (createdAt,id) pair at 50 % | 664 / 698 | 3.99 / 5.63 | - | D-ix | 200 | 100 | pass |
| Q4c page after a (createdAt,id) pair at 90 % | 236 / 276 | 4.16 / 5.64 | - | D-ix | 200 | 100 | pass |
| Q5 status = rare, first page by createdAt | 156 / 174 | 3.83 / 5.15 | - | D-ix | 200 | 100 | pass |
| Q6 status = commonest, first page by createdAt | 567 / 632 | 3.89 / 5.25 | - | D-ix | 200 | 100 | pass |
| Q7 city contains substring (any case), first page by position | 1279 / 1401 | 41.6 / 87.1 | - | D-ix | 200 | 100 | pass |
| Q7z city contains a substring nothing matches, first page | 1285 / 1597 | 2401 / 2596 | - | D | 30 | 100 | FAIL |
| Q8s people of a small company, by position | 126 / 146 | 1.39 / 1.92 | - | D-ix | 200 | 100 | pass |
| Q8l people of the largest company, first page by position | 174 / 193 | 3.52 / 5.03 | - | D-ix | 200 | 100 | pass |
| Q9 60 records by key, one statement | 4.16 / 6.22 | 4.28 / 5.84 | - | D-ix | 200 | 100 | pass |
| Q10 60 records by data.id IN list of 60 | 122 / 141 | 144 / 177 | - | D | 200 | 100 | FAIL |
| Q11a count not deleted | 953 / 1026 | 46.0 / 50.2 | - | D-ix | 200 | 300 | pass |
| Q11b count not deleted, status = rare | 152 / 173 | 1.36 / 2.27 | 1.39 / 2.28 | D-ix | 200 | 300 | pass |
| Q11c count not deleted, city contains substring | 1272 / 1450 | 2283 / 2457 | - | D | 30 | 300 | FAIL |
| Q12 one record by key | 0.23 / 0.33 | 0.23 / 0.37 | - | D | 200 | 100 | pass |
| Q1-W2 first page by position, in the second workspace (10,000 people) | 103 / 111 | 99.0 / 108 | - | D-ix | 200 | 100 | FAIL |

### What the planner did

Leaf first, `>` is the data flow. A `Sort` means the ordering was done on rows the scan produced; a scan with no `Sort` after it delivered the order itself.

| Query | variant | plan | returned |
|---|---|---|---|
| Q1 | D | TableScan > Sort > Limit > SelectProject | 60 rows |
| Q2 | D | TableScan > Sort > Limit > SelectProject | 60 rows |
| Q2m | D | TableScan > Sort > Limit > SelectProject | 60 rows |
| Q3 | D | TableScan > Sort > Limit > SelectProject | 60 rows |
| Q4a | D | TableScan > Sort > Limit > SelectProject | 60 rows |
| Q4b | D | TableScan > Sort > Limit > SelectProject | 60 rows |
| Q4c | D | TableScan > Sort > Limit > SelectProject | 60 rows |
| Q5 | D | TableScan > Sort > Limit > SelectProject | 60 rows |
| Q6 | D | TableScan > Sort > Limit > SelectProject | 60 rows |
| Q7 | D | TableScan > Filter > Sort > Limit > SelectProject | 60 rows |
| Q7z | D | TableScan > Filter > Sort > Limit > SelectProject | 0 rows |
| Q8s | D | TableScan > Sort > Limit > SelectProject | 6 rows |
| Q8l | D | TableScan > Sort > Limit > SelectProject | 60 rows |
| Q9 | D | Values > SelectProject | 60 rows |
| Q10 | D | TableScan > SelectProject | 60 rows |
| Q11a | D | TableScan > Aggregate > SelectProject | count 97012 |
| Q11b | D | TableScan > Aggregate > SelectProject | count 969 |
| Q11c | D | TableScan > Filter > Aggregate > SelectProject | count 2953 |
| Q12 | D | Values > SelectProject | 1 rows |
| Q1-W2 | D | TableScan > Sort > Limit > SelectProject | 60 rows |
| Q1 | D-ix | IndexScan(ix_pos) > SelectProject | 60 rows |
| Q2 | D-ix | IndexScan(ix_created) > SelectProject | 60 rows |
| Q2m | D-ix | IndexScan(ix_company) > Sort > Limit > SelectProject | 60 rows |
| Q3 | D-ix | IndexScan(ix_last) > SelectProject | 60 rows |
| Q4a | D-ix | IndexScan(ix_created) > Filter > Limit > SelectProject | 60 rows |
| Q4b | D-ix | IndexScan(ix_created) > Filter > Limit > SelectProject | 60 rows |
| Q4c | D-ix | IndexScan(ix_created) > Filter > Limit > SelectProject | 60 rows |
| Q5 | D-ix | IndexScan(ix_status) > SelectProject | 60 rows |
| Q6 | D-ix | IndexScan(ix_status) > SelectProject | 60 rows |
| Q7 | D-ix | IndexScan(ix_pos) > Filter > Limit > SelectProject | 60 rows |
| Q7z | D-ix | IndexScan(ix_pos) > Filter > Limit > SelectProject | 0 rows |
| Q8s | D-ix | IndexScan(ix_company) > SelectProject | 6 rows |
| Q8l | D-ix | IndexScan(ix_company) > SelectProject | 60 rows |
| Q9 | D-ix | Values > SelectProject | 60 rows |
| Q10 | D-ix | TableScan > SelectProject | 60 rows |
| Q11a | D-ix | IndexCountScan > SelectProject | count 133083 |
| Q11b | D-ix | IndexCountScan > SelectProject | count 969 |
| Q11c | D-ix | IndexScan(ix_company) > Filter > Aggregate > SelectProject | count 4031 |
| Q12 | D-ix | Values > SelectProject | 1 rows |
| Q11b | D-hint | IndexCountScan > SelectProject | count 969 |
| Q1-W2 | D-ix | TableScan > Sort > Limit > SelectProject | 60 rows |

### Writes (query 13), each with its event

| Index state | create one p95 ms | replace one p95 ms | read + replace p95 ms | 60 creates p95 ms | create median | replace median | 60 median |
|---|---|---|---|---|---|---|---|
| no index | 8.99 (pass) | 10.8 (pass) | 11.5 | 36.1 (pass) | 6.78 | 7.04 | 28.2 |
| no index, no events | 6.46 (pass) | 5.36 (pass) | 6.28 | 14.6 (pass) | 4.04 | 4.08 | 11.0 |
| indexes, right after the builds | 11.8 (pass) | 12.8 (pass) | 13.5 | 45.3 (pass) | 8.77 | 9.36 | 38.8 |
| indexes, repeated | 10.9 (pass) | 11.3 (pass) | 11.8 | 46.7 (pass) | 8.40 | 7.98 | 39.9 |
| indexes, repeated, no events | 7.61 (pass) | 6.75 (pass) | 7.74 | 28.0 (pass) | 5.15 | 4.49 | 22.7 |

Bars: create or replace one 30 ms, 60 creates 200 ms (p95).

### Indexes

| Index | fields | build s | directory growth MiB |
|---|---|---|---|
| ix_pos | data.deletedAt, data.position | 2.4 | 53 |
| ix_created | data.deletedAt, data.createdAt, data.id | 2.1 | 9 |
| ix_last | data.deletedAt, data.name.lastName, data.id | 1.5 | 30 |
| ix_status | data.deletedAt, data.status, data.createdAt, data.id | 1.6 | 33 |
| ix_company | data.deletedAt, data.companyId, data.position | 1.6 | 29 |

### Store directory size

- before the first index: 0.13 GiB
- after everything: 0.44 GiB

### Small objects without any index, at 100,000

A scan and sort of a whole object, first page by position, 200 runs; the one table is the key range of the object inside the 100,000-person table, layout D the object's own table.

| Object of | one table: median / p95 ms | table per object: median / p95 ms | bar |
|---|---|---|---|
| 1000 records | 17.2 / 24.1 | 14.0 / 22.1 | 100 (500 at 1,000,000) |
| 2000 records | 25.2 / 27.6 | 21.7 / 24.8 | 100 (500 at 1,000,000) |
| 5000 records | 57.4 / 78.9 | 51.6 / 57.2 | 100 (500 at 1,000,000) |
| 10000 records | 116 / 159 | 100 / 106 | 100 (500 at 1,000,000) |
| 20000 records | 227 / 302 | 204 / 221 | 100 (500 at 1,000,000) |

## Results at 1,000,000 people

Not measured yet.

Writes at 1,000,000:

Not measured yet.



### Layout D at 1,000,000 in full

Not measured yet.

### Small objects without any index, at 1,000,000

Not measured yet.

## The index sweep at 1,000,000

Writes on `person` (p95 ms, median in brackets) with 0, 7, 20, 50 indexes in each layout, store size on disk, and a create on a small other object; right after the last build of each step, and again after 300 s idle.

Not measured yet.
