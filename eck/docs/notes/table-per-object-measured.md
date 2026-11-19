# One table against a table per object, measured (WP-046)

**Reads: the two layouts meet the same bars, with an index per ordering, and miss the same ones.** At 1,000,000 people (bar 500 ms a page, 2 s a count) the one table and a table per object both need an index per ordering: without them a first page takes 10-11.5 s (p95) in layout D (1.1-6.7 s for the cursor pages beyond 10 %, the selective filters and the company lists) and 11-13 s in the one table's key range; with them Q1-Q6, Q7, Q8, Q9, Q11b and Q12 are at p95 0.3-8.5 ms in both (Q7: 100 ms in D, 105 ms in the one table) and the counts at 286 ms (D) and 196 ms (one table). Both fail Q2m (a tie-break against the scan), Q7z (a substring nothing matches), Q10 (60 ids in one `IN`) and Q11c (count with a substring), with or without indexes (layout D's by-key lookup, Q9, is 5.7 ms). At 100,000 (bar 100 ms) the result is the same, except Q7 (87 ms in D, 124 ms in the one table) and that the one table's indexes also cover the 10,000-person table of the second workspace, which has none in layout D (108 ms p95).

**Writes: the price of many indexes is where the layouts differ.** On `person`, 5 minutes after the last build, 1,000,000 people, p95 (bars: create or replace 50 ms, 60 creates 300 ms):

| indexes | create, one table | create, layout D | 60 creates, one table | 60 creates, layout D | create on a small other object, one table | ... layout D |
|---|---|---|---|---|---|---|
| 0 | 15.4 | 11.1 | 58 | 31 | 10.8 | 10.9 |
| 7 | 11.8 | 8.9 | 74 | 51 | 16.1 | 10.7 |
| 20 | 64 | 12.2 | **825** | 57 | 64 | 8.2 |
| 35 | 88 | 18.9 | **944** | 164 | 83 | 12.1 |
| 37 | 170 | - | **1,406** | - | 99 | - |
| 50 | not reached | 25.4 | not reached | 243 | not reached | 11.0 |

Layout D meets every write bar at 50 indexes; the one table meets them at 7 and misses the bars from 20 (60 creates 825 ms; create 64 ms) and, with each index added, a create on a small object that has none of the indexed keys costs more (16 ms with 7, 99 ms with 37), because every index of the shared table holds every row; in layout D a small object's table is untouched (11 ms with 50). **The one table could not be taken to 50 indexes on this machine**: its store directory was 16.6 GiB at 37 indexes and the run stopped there at 9.8 GiB free (the limit set was 10); layout D reached 50 at 10.7 GiB. Right after an index build writes are slow in both layouts (a create at 7 indexes: 61 ms p95 in D and 102 ms in the one table, against 9 and 12 ms five minutes later; in the one table with 20 or more indexes they are still slow after five minutes). Without any index, a first page by scan and sort of a whole object costs 16 ms p95 at 1,000 records, 57 ms at 5,000 and 109 ms at 10,000 in layout D (one table: 17, 65, 132 ms): **no index is needed up to about 9,000 records in layout D and about 6,000-7,500 in the one table at a 100 ms bar**, and both layouts are under 500 ms up to the largest size tested, 20,000 (221 and 253 ms).

Everything below was measured by `eck/crates/crm-bench`; the numbers are in the `table-per-object-*.json` files beside this one and in `one-table-results-*.json` (WP-043, `one-table-measured.md`). The bars are WP-043's, unchanged.

**A correction to WP-043's notes.** They speak of "all seven indexes" in the state `all indexes, repeated`. Seven indexes were *built* in that run, but `ix_ws_obj` (variant B's) was removed before variant C's six were built; the write measurements `+ix_dataid` and `all indexes, repeated` ran with **six** indexes on the shared table, not seven. The WP-043 write numbers are for six; this package's sweep is the first with seven, twenty and fifty.

## The two layouts, and what was done to them

- **One table (WP-043).** `crm_record`, key `<workspace>/<object>/<id>`, indexes `(workspace, object, data.deletedAt, <key>[, data.id])` and `(data.id, workspace, object)`. The one-table read numbers are WP-043's own (variant C, or C-hint where the plan did not use its index), not re-measured; the sweep and the small-object test were run on freshly generated stores.
- **Layout D (this package, in the benchmark only).** One table per object, `crm_r_<object id as 32 hex digits>`, record id = the record's UUID, a row is `{id, data, rev}` and nothing else (the workspace is neither in the name nor in the key). 23 tables (person, company, twenty other objects, the second workspace's person), and five more for the size test. Indexes per table: `(data.deletedAt, <key>[, data.id])` - the same five orderings and filters as variant C without the `workspace, object` prefix (`ix_pos`, `ix_created`, `ix_last`, `ix_status`, `ix_company`), and **no** index for lookups by id: the record id is the key. The `person` table has the indexes; the other tables (company, the small objects, the second workspace's people) have none unless a test says so.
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

| Query | one table, best of C / C-hint: median / p95 | table per object, no index | table per object, with index | bar p95 | one table | D, no index | D, with index |
|---|---|---|---|---|---|---|---|
| Q1 first page by position asc | 3.83 / 5.36 | 10098 / 10818 | 5.89 / 7.89 | 500 | pass | **FAIL** | pass |
| Q2 first page by createdAt desc, id desc | 3.84 / 4.74 | 10336 / 11081 | 6.22 / 7.98 | 500 | pass | **FAIL** | pass |
| Q2m first page by createdAt desc, id ASC (mixed directions) | 18466 / 22343 | 10272 / 10718 | 17268 / 31062 | 500 | **FAIL** | **FAIL** | **FAIL** |
| Q3 first page by name.lastName asc, id asc | 5.15 / 7.52 | 10309 / 10436 | 3.55 / 4.90 | 500 | pass | **FAIL** | pass |
| Q4a page after a (createdAt,id) pair at 10 % | 6.02 / 8.53 | 10799 / 11489 | 4.45 / 6.24 | 500 | pass | **FAIL** | pass |
| Q4b page after a (createdAt,id) pair at 50 % | 4.98 / 7.12 | 6460 / 6744 | 4.32 / 6.29 | 500 | pass | **FAIL** | pass |
| Q4c page after a (createdAt,id) pair at 90 % | 4.65 / 6.39 | 2202 / 2431 | 4.17 / 5.51 | 500 | pass | **FAIL** | pass |
| Q5 status = rare, first page by createdAt | 4.01 / 5.57 | 1325 / 1442 | 3.58 / 4.61 | 500 | pass | **FAIL** | pass |
| Q6 status = commonest, first page by createdAt | 4.04 / 6.04 | 5728 / 5950 | 3.59 / 4.53 | 500 | pass | **FAIL** | pass |
| Q7 city contains substring (any case), first page by position | 44.8 / 105 | 12657 / 13208 | 40.1 / 100 | 500 | pass | **FAIL** | pass |
| Q7z city contains a substring nothing matches, first page | 20534 / 21467 | 12884 / 13282 | 19669 / 20534 | 500 | **FAIL** | **FAIL** | **FAIL** |
| Q8s people of a small company, by position | 1.85 / 3.03 | 1070 / 1182 | 1.38 / 2.07 | 500 | pass | **FAIL** | pass |
| Q8l people of the largest company, first page by position | 4.44 / 6.17 | 1331 / 1381 | 3.68 / 4.82 | 500 | pass | **FAIL** | pass |
| Q9 60 records by key, one statement | 4.53 / 6.57 | 4.24 / 5.73 | 4.17 / 5.73 | 500 | pass | pass | pass |
| Q10 60 records by data.id IN list of 60 | 2133 / 2751 | 1025 / 1158 | 1073 / 2481 | 500 | **FAIL** | **FAIL** | **FAIL** |
| Q11a count not deleted | 166 / 196 | 9592 / 9647 | 256 / 286 | 2000 | pass | **FAIL** | pass |
| Q11b count not deleted, status = rare | 2.99 / 4.18 | 1329 / 1517 | 2.49 / 3.56 | 2000 | pass | pass | pass |
| Q11c count not deleted, city contains substring | 21734 / 22656 | 12431 / 13379 | 19954 / 20593 | 2000 | **FAIL** | **FAIL** | **FAIL** |
| Q12 one record by key | 0.19 / 0.29 | 0.22 / 0.27 | 0.22 / 0.28 | 500 | pass | pass | pass |
| Q1-W2 first page by position, in the second workspace (10,000 people) (D: its table has no index) | 3.64 / 5.20 | 102 / 110 | 104 / 113 | 500 | pass | pass | pass |
| Q10s 60 records by data.id IN, as two statements of 30 (the planner expands an IN list of at most 32) | 7.54 / 10.1 | - | - | 500 | pass | - | - |

Writes at 1,000,000:

| Write (p95 ms, median in brackets) | one table, all indexes (WP-043, repeated) | one table, no index | D, no index (with events) | D, no index, no events | D, 5 indexes (repeated) | D, 5 indexes, no events | bar |
|---|---|---|---|---|---|---|---|
| create one | 14.5 (10.8) | 8.94 (7.08) | 9.21 (7.30) | 5.25 (4.17) | 15.0 (9.94) | 8.99 (5.65) | 50 |
| replace one | 11.6 (9.09) | 10.2 (7.68) | 10.5 (7.79) | 6.74 (4.50) | 12.5 (7.66) | 6.04 (4.59) | 50 |
| 60 creates | 64.3 (53.3) | 35.2 (29.5) | 32.2 (26.4) | 15.2 (12.1) | 51.2 (43.1) | 31.2 (26.0) | 300 |

**Reading the 1,000,000 results.**

- *Reads.* The picture of 100,000 repeats at ten times the size. Without an index a table per object is a table scan: 10.1 s median for the first page by position (p95 10.8 s), 6.5 s for the page after a cursor at 50 % of the list, 2.2 s at 90 %, 9.6 s for the count of not-deleted people - about 10 microseconds a row, the same at both sizes. With `person`'s five indexes every ordered page is an `IndexScan` with no `Sort`, 2.1-8 ms p95 for Q1-Q6, Q8s and Q8l (the one table with its six: 3.0-8.5 ms), the by-key lookup Q9 is 5.7 ms (6.6 ms in the one table), one record by key 0.3 ms in both. In layout D Q7 (the substring page) is 100 ms p95, in the one table 105 ms; both pass the 500 ms bar of this size. The counts: 286 ms p95 in layout D, 196 ms in the one table (both `IndexCountScan`; the difference was not investigated). The 60-id lookup in one `IN` (Q10) is a table scan with a pushed-down filter in layout D whether `person` has indexes or not (1.0 s median, 1.2 s p95 without; the run with indexes had a p95 of 2.5 s over 30 runs, the median 1.1 s); in the one table its best form, a hint, was 2.1 s median. The queries that failed in every one-table variant fail in layout D, with and without indexes: Q2m (17 s with its indexes, the planner picking `ix_company` and sorting), Q7z (19.7 s), Q10, Q11c (20 s). **A table per object does not make any of the four fail less; for the by-id lookup the record id being the key does: Q9, 5.7 ms.**
- *Planner.* In layout D nothing needed a hint (the one `D-hint` measurement, Q11b, changed nothing); in the one table Q10 and Q10s needed one. In layout D the planner never has to choose among indexes of other objects, but it still chooses among the five of one table and picks `ix_company` for a query no index serves (Q2m), as it did in the one table.
- *Loading.* 1,130,000 rows into 23 tables by bulk `INSERT` (5,000 rows a statement, no events): 145 s = **7,813 rows/s**, 1.06 GiB; the one table by `Store::apply` with events: 452 s = 2,499 rows/s (WP-043's run: 443 s, 2,548 rows/s), 2.48 GiB. The ratio 3 is the path, not the layout (see "Layout D at 100,000"); the events are most of the difference in size.
- *Index builds.* Layout D: 16.4-18.7 s each for `person`'s five at 1,000,000 (1.0 million entries each); in the sweep 19.7 s on average over 50 (15-24 s each; 7 indexes 134 s, the next 13 228 s). The one table: 22-35 s each in WP-043, in the sweep 39 s on average over 37 builds (median 34 s) - but with two builds of 92 s and 207 s (`ix_x12` and `ix_x28`) that coincided with something else the engine was doing. The one table's indexes hold one entry for each of its 1.13 million rows (and the rows the benchmark adds), layout D's `person` indexes 1.0 million.
- *Size on disk.* After the load: 1.06 GiB (D, no events) and 2.48 GiB (one table, with events). The store directory after each step of the sweep (growing as the benchmark writes about 12,600 rows and their events a round, and shrinking when the engine compacts - it fell by 2.4 GiB during one idle period): one table 5.4 GiB with 7 indexes, 10.0-12.4 with 20, 15.7-17.2 with 35, 16.6 with 37; layout D 2.5-2.7 with 7, 5.0 with 20, 7.9 with 35, 10.6-10.7 with 50. Per index, about 0.4 GiB in the one table (17.2 - 2.6 over 35 = 0.42; 16.6 - 2.6 over 37 = 0.38) and 0.19 GiB in layout D (10.7 - 1.1 over 50). These figures contain log garbage that has not yet been compacted; store sizes at the end of the runs: 2.38 GB for layout D after the run (5 indexes), 11.48 GB for layout D after the sweep (50), 17.75 GB for the one table after the sweep (37).
- *The sweep.* The table in the head of this file has the p95s; the full table (median in brackets, replace, right after the build and after 300 s idle) is below. In layout D every number stays inside the bars up to 50 indexes (create 25 ms, replace 16 ms, 60 creates 243 ms p95 after idle; medians 15.6, 9.9, 120 ms against 8.7, 8.1, 27 ms with no index: a create is 1.8 times, a batch of 60 4.5 times as slow with 50 indexes as with none). In the one table the medians after idle rise from 10.0 / 8.7 / 33 ms (no index) to 9.2 / 8.5 / 59 (7 indexes), 52.8 / 35.9 / 441 (20), 75.0 / 39.8 / 630 (35), 85.6 / 38.8 / 657 (37): a create is 8 times as slow with 37 indexes as with none, a batch of 60 20 times. Between 7 and 35 indexes the one table adds about 2.4 ms to a create's median per index and layout D about 0.3 ms per index (6.95 to 14.5 ms over 28). The like-for-like comparison without or with few indexes is within a millisecond or two (no index: create median 7.3 ms in D against 7.1 ms in the one table at WP-043's measure; 8.7 against 10.0 ms in this sweep, a run in which the one table's step 0 may have been a little disturbed by something else on the machine - the number was not repeated).
- *A create on a small other object* while the indexes exist, median (p95): one table 7.8 (10.8) ms with no index, 12.1 (16.1) with 7, 46.7 (64.2) with 20, 67.6 (82.6) with 35, 80.7 (99.0) with 37; layout D 7.9 (10.9), 6.1 (10.7), 6.0 (8.2), 7.3 (12.1), 7.2 (11.0) with 50. In the one table a record of an object that has none of the indexed keys is written into every index of the table (`NONE` entries); in layout D its table has no index at all. This is the measured form of the observation in `one-table-measured.md` that an index defined for one object is an index of the whole table.
- *The event.* One event insert adds to a write in layout D (median, no index / five indexes): create 3.1 / 4.3 ms (7.30 vs 4.17 ms; 9.94 vs 5.65), replace 3.3 / 3.1 ms, a batch of 60 14 / 17 ms (26.4 vs 12.1; 43.1 vs 26.0), about 0.24-0.29 ms per event row; in the sweep's `person` writes (no index, 5.45 ms p95 / 4.32 median without the event, 11.1 / 8.67 with it) 4.4 ms. That is the statements for the event row, the sequence update and their read-backs in the same transaction. The one table's `apply` always writes the event, so there is no one-table figure without it.

**What was seen about slow writes right after an index build.**

- It is real, at 1,000,000, in both layouts, and it recovers: a create on `person` right after the builds of a step, p95 (median): layout D with 7 indexes 61.3 (27.6) ms, after 300 s idle 8.9 (7.0); with 20: 102 (52.0) then 12.2 (8.6); with 35: 56.8 (38.0) then 18.9 (14.5); with 50: 140 (45.4) then 25.4 (15.6). The one table with 7: 102 (32.9) then 11.8 (9.2); with 20: 181 (63.2) then 64.2 (52.8) - it did **not** recover to its idle level of a smaller step within five minutes; with 35: 216 (81.0) then 88.4 (75.0); with 37: 224 (90.0) then 170 (85.6). A batch of 60 creates right after the builds: D 115, 205, 380, 478 ms p95; one table 295, 577, 921, 1,190 ms. WP-043's run showed the same at 1,000,000 (35.9-168 ms right after builds, 14.5 ms in the repeat an hour later).
- It is not specific to the table that was indexed: a create on a **small other object** (D: its own table with no index) was slow right after the builds too - 65.5 ms p95 at 35 indexes and 47.7 at 50 in layout D, against 12.1 and 11.0 ms five minutes later. So whatever it is, it is not the cost of maintaining the new indexes on the writes (those writes touch none of them in layout D); it is a state of the engine as a whole.
- What coincides with it: the store directory shrinks during the idle period (layout D with 7 indexes: 2.71 to 2.49 GiB; the one table with 20: 12.37 to 10.02 GiB, while the rounds themselves add a few tens of MiB); the builds of single indexes in the one table that took 92 s and 207 s instead of 34 s and the idle round that did not recover with 20 and 37 indexes. All of this fits background work of SurrealKV (merging or compacting the log that the build wrote) running concurrently with the foreground writes; it was **not** isolated: no engine setting was changed and nothing in the benchmark can tell compaction from any other cause. What is measured: five minutes of idle time is enough in layout D at every step, and is not enough in the one table at 20 indexes and above, where after idle a create still has a p95 of 64-170 ms (bar 50 ms) and a batch of 60 825-1,406 ms (bar 300 ms).
- Practical reading of the numbers only: a service that defines an index while writes continue should expect the writes of the whole database - not only of the table - to be 3-10 times slower (p95) for minutes; the engine's recovery time grew with the number of indexes already defined.

**Where each layout stands against the bars, in one paragraph.** Reads: identical pass/fail sets at both sizes once the indexes exist, and neither passes any list page without one except for objects of up to about 9,000 (layout D) and 6,000-7,500 (one table) records. Writes: both pass every bar with up to about 7 indexes; layout D keeps passing to 50 on this machine (p95 25 / 16 / 243 ms), the one table misses the create and batch bars from 20 and was at 37 indexes when the disk ran out. Disk: 0.19 GiB per index in layout D against about 0.4 GiB in the one table, at 1.0 and 1.13 million entries. Bulk load path: 7,800 rows/s without events against 2,500 rows/s with them (not a layout comparison).

**Small objects without any index (1,000,000-person stores).** First page by position, scan and sort of the whole object, 200 runs each; one table = the key range of the object inside the 1,000,000-person table. (the table is under "Small objects without any index, at 1,000,000" below; p95 in ms: one table 17.0, 28.3, 65.2, 132, 253 and layout D 15.7, 25.0, 57.4, 109, 221 for 1,000, 2,000, 5,000, 10,000 and 20,000 records.) (the 100,000-person stores gave the same figures within noise: one table 24, 28, 79, 159, 302 ms; layout D 22, 25, 57, 106, 221 ms.) The scan costs 10 (D) to 12 (one table) microseconds a record, independent of the size of the table it sits in. At a 100 ms bar, linear interpolation between the sizes measured puts the limit at about 9,100 records (layout D, 1M store; 9,400 in the 100k store) and 7,600 (one table, 1M store; 6,300 in the 100k store); at the 500 ms bar of 1,000,000-record tables every size tested passes, and a straight line through 10,000 and 20,000 puts the limit at about 45,000 (D) and 40,000 (one table) - **an extrapolation, nothing above 20,000 was measured.**

**What could not be measured, or measured only in part.**

- **50 indexes in the one table.** The run reached 37 and stopped at 9.8 GiB free (the 10 GiB limit set for it); the store was 16.6 GiB then. The step-50 row of the sweep is 37 indexes. From the per-index growth (about 0.4 GiB), 50 would take about 21 GiB of store on a machine whose free space was 25-30 GiB at the start of each run, and the machine was not moved. The trend in the table (create p95 after idle 64, 88, 170 ms at 20, 35, 37) is measured; any figure for 50 would be an extrapolation and none is given.
- **The sweep rounds are 200 runs each** (5 and 3 untimed first); the p95 of 200 is the 190th value.
- **The one-table read numbers are WP-043's**, from before this package, not re-measured in the same session as layout D's; layout D's scan figures (10 microseconds a row) against the one table's key range (16 at 100,000, 11-12 at 1,000,000 in WP-043) are therefore from different sessions, and the comparison of scan speed is not a finding of this package.
- **Layout D's write path is the benchmark's own** (`perobject.rs`), shaped after `apply` but without its conflict handling and checks beyond the revision; and **its load wrote no events**, so its event table is empty at the start of the writes, while the one table's has 1.13 million events from the load. Whether a 1.13-million-event table slows an insert into it was not isolated; the "D, no index, no events" column of the writes table is the nearest to a layout-neutral write.
- **Disturbance.** No other process was seen competing during the 1,000,000 runs (the other worker's build ran in a different directory, and nothing in the numbers shows it), but nothing was monitored: the one table's step 0 (create median 10.0 ms against 8.7 in layout D's) and the 7-indexes after-idle rounds (9.2 against 7.0) differ by amounts that are within what a disturbance could do. The slow writes after builds were reproduced in WP-043's run (before this package) and in both layouts here, so they are not one disturbance.
- **What a table per object costs outside these queries** is not measured: creating a table (`DEFINE TABLE`) when a user creates an object, the number of tables a workspace has (23 here; the table definitions are catalogue entries and were not counted), a query that reads across objects (relations are loaded by one query per level, so a relation to another object is a query on its table), a view or filter on a custom object created at run time, the cost of tables at start-up (opening the 23-table store took no measurable time next to the runs), backup, and the synchronisation consequences - the supervisor's to weigh.
- **Also left out, as in WP-043:** cold cache, concurrent readers and writers, a second node synchronising, other query shapes (several filters, `OR` across fields, relations), other data shapes, other machines, and per-index size apart from the directory growth above.

### Layout D at 1,000,000 in full

### Reads: median / p95 in ms, per variant

Variants: A = key range, no index; B = workspace/object filter with an index on those two; C-range = A's statement with C's indexes defined; C = workspace/object filter with C's indexes, the planner's own choice; C-hint = C with `WITH INDEX`, measured where C's plan did not use the index meant for the query; D = a table per object, no index; D-ix = layout D with its indexes, the planner's own choice; D-hint = D-ix with `WITH INDEX` where its plan did not use the index meant for the query. A dash means not measured. `runs` is the number of timed runs of the best variant.

| Query | D | D-ix | D-hint | best | runs | bar p95 | verdict |
|---|---|---|---|---|---|---|---|
| Q1 first page by position asc | 10098 / 10818 | 5.89 / 7.89 | - | D-ix | 200 | 500 | pass |
| Q2 first page by createdAt desc, id desc | 10336 / 11081 | 6.22 / 7.98 | - | D-ix | 200 | 500 | pass |
| Q2m first page by createdAt desc, id ASC (mixed directions) | 10272 / 10718 | 17268 / 31062 | - | D | 7 | 500 | FAIL |
| Q3 first page by name.lastName asc, id asc | 10309 / 10436 | 3.55 / 4.90 | - | D-ix | 200 | 500 | pass |
| Q4a page after a (createdAt,id) pair at 10 % | 10799 / 11489 | 4.45 / 6.24 | - | D-ix | 200 | 500 | pass |
| Q4b page after a (createdAt,id) pair at 50 % | 6460 / 6744 | 4.32 / 6.29 | - | D-ix | 200 | 500 | pass |
| Q4c page after a (createdAt,id) pair at 90 % | 2202 / 2431 | 4.17 / 5.51 | - | D-ix | 200 | 500 | pass |
| Q5 status = rare, first page by createdAt | 1325 / 1442 | 3.58 / 4.61 | - | D-ix | 200 | 500 | pass |
| Q6 status = commonest, first page by createdAt | 5728 / 5950 | 3.59 / 4.53 | - | D-ix | 200 | 500 | pass |
| Q7 city contains substring (any case), first page by position | 12657 / 13208 | 40.1 / 100 | - | D-ix | 200 | 500 | pass |
| Q7z city contains a substring nothing matches, first page | 12884 / 13282 | 19669 / 20534 | - | D | 7 | 500 | FAIL |
| Q8s people of a small company, by position | 1070 / 1182 | 1.38 / 2.07 | - | D-ix | 200 | 500 | pass |
| Q8l people of the largest company, first page by position | 1331 / 1381 | 3.68 / 4.82 | - | D-ix | 200 | 500 | pass |
| Q9 60 records by key, one statement | 4.24 / 5.73 | 4.17 / 5.73 | - | D-ix | 200 | 500 | pass |
| Q10 60 records by data.id IN list of 60 | 1025 / 1158 | 1073 / 2481 | - | D | 30 | 500 | FAIL |
| Q11a count not deleted | 9592 / 9647 | 256 / 286 | - | D-ix | 200 | 2000 | pass |
| Q11b count not deleted, status = rare | 1329 / 1517 | 2.83 / 4.21 | 2.49 / 3.56 | D-hint | 200 | 2000 | pass |
| Q11c count not deleted, city contains substring | 12431 / 13379 | 19954 / 20593 | - | D | 7 | 2000 | FAIL |
| Q12 one record by key | 0.22 / 0.27 | 0.22 / 0.28 | - | D | 200 | 500 | pass |
| Q1-W2 first page by position, in the second workspace (10,000 people) | 102 / 110 | 104 / 113 | - | D | 200 | 500 | pass |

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
| Q8s | D | TableScan > Sort > Limit > SelectProject | 5 rows |
| Q8l | D | TableScan > Sort > Limit > SelectProject | 60 rows |
| Q9 | D | Values > SelectProject | 60 rows |
| Q10 | D | TableScan > SelectProject | 60 rows |
| Q11a | D | TableScan > Aggregate > SelectProject | count 969995 |
| Q11b | D | TableScan > Aggregate > SelectProject | count 9673 |
| Q11c | D | TableScan > Filter > Aggregate > SelectProject | count 29526 |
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
| Q8s | D-ix | IndexScan(ix_company) > SelectProject | 2 rows |
| Q8l | D-ix | IndexScan(ix_company) > SelectProject | 60 rows |
| Q9 | D-ix | Values > SelectProject | 60 rows |
| Q10 | D-ix | TableScan > SelectProject | 60 rows |
| Q11a | D-ix | IndexCountScan > SelectProject | count 1006066 |
| Q11b | D-ix | IndexCountScan > SelectProject | count 9673 |
| Q11c | D-ix | IndexScan(ix_company) > Filter > Aggregate > SelectProject | count 30604 |
| Q12 | D-ix | Values > SelectProject | 1 rows |
| Q11b | D-hint | IndexCountScan > SelectProject | count 9673 |
| Q1-W2 | D-ix | TableScan > Sort > Limit > SelectProject | 60 rows |

### Writes (query 13), each with its event

| Index state | create one p95 ms | replace one p95 ms | read + replace p95 ms | 60 creates p95 ms | create median | replace median | 60 median |
|---|---|---|---|---|---|---|---|
| no index | 9.21 (pass) | 10.5 (pass) | 11.2 | 32.2 (pass) | 7.30 | 7.79 | 26.4 |
| no index, no events | 5.25 (pass) | 6.74 (pass) | 7.53 | 15.2 (pass) | 4.17 | 4.50 | 12.1 |
| indexes, right after the builds | 83.2 (FAIL) | 45.1 (pass) | 45.9 | 112 (pass) | 40.4 | 20.0 | 72.3 |
| indexes, repeated | 15.0 (pass) | 12.5 (pass) | 13.2 | 51.2 (pass) | 9.94 | 7.66 | 43.1 |
| indexes, repeated, no events | 8.99 (pass) | 6.04 (pass) | 6.61 | 31.2 (pass) | 5.65 | 4.59 | 26.0 |

Bars: create or replace one 50 ms, 60 creates 300 ms (p95).

### Indexes

| Index | fields | build s | directory growth MiB |
|---|---|---|---|
| ix_pos | data.deletedAt, data.position | 18.7 | 655 |
| ix_created | data.deletedAt, data.createdAt, data.id | 16.5 | 293 |
| ix_last | data.deletedAt, data.name.lastName, data.id | 16.5 | -295 |
| ix_status | data.deletedAt, data.status, data.createdAt, data.id | 16.4 | 657 |
| ix_company | data.deletedAt, data.companyId, data.position | 17.2 | -105 |

### Store directory size

- before the first index: 1.06 GiB
- after everything: 2.18 GiB

### Small objects without any index, at 1,000,000

| Object of | one table: median / p95 ms | table per object: median / p95 ms | bar |
|---|---|---|---|
| 1000 records | 14.7 / 17.0 | 13.3 / 15.7 | 100 (500 at 1,000,000) |
| 2000 records | 25.7 / 28.3 | 22.3 / 25.0 | 100 (500 at 1,000,000) |
| 5000 records | 60.6 / 65.2 | 52.8 / 57.4 | 100 (500 at 1,000,000) |
| 10000 records | 117 / 132 | 102 / 109 | 100 (500 at 1,000,000) |
| 20000 records | 231 / 253 | 202 / 221 | 100 (500 at 1,000,000) |

## The index sweep at 1,000,000

Writes on `person` (p95 ms, median in brackets) with 0, 7, 20, 50 indexes in each layout, store size on disk, and a create on a small other object; right after the last build of each step, and again after 300 s idle.

| Layout | indexes | when | build s (this step) | store GiB | create one | replace one | 60 creates | create on a small other object | create, no events |
|---|---|---|---|---|---|---|---|---|---|
| one table | 0 | no index | - | 2.58 | 15.4 (10.0) | 13.7 (8.70) | 58.4 (32.6) | 10.8 (7.83) | - |
| one table | 7 | right after the build | 196 | 5.41 | 102 (32.9) | 38.9 (24.8) | 295 (236) | 32.7 (15.1) | - |
| one table | 7 | after 300 s idle | - | 5.32 | 11.8 (9.21) | 10.5 (8.51) | 73.7 (59.2) | 16.1 (12.1) | - |
| one table | 20 | right after the build | 490 | 12.37 | 181 (63.2) | 48.5 (40.2) | 577 (467) | 75.9 (57.8) | - |
| one table | 20 | after 300 s idle | - | 10.02 | 64.2 (52.8) | 45.2 (35.9) | 825 (441) | 64.2 (46.7) | - |
| one table | 35 | right after the build | 693 | 15.67 | 216 (81.0) | 90.4 (48.6) | 921 (729) | 112 (88.9) | - |
| one table | 35 | after 300 s idle | - | 17.21 | 88.4 (75.0) | 50.8 (39.8) | 944 (630) | 82.6 (67.6) | - |
| one table | 37 | right after the build | 76 | 16.61 | 224 (90.0) | 64.4 (50.8) | 1190 (714) | 94.3 (69.0) | - |
| one table | 37 | after 300 s idle | - | 16.59 | 170 (85.6) | 71.0 (38.8) | 1406 (657) | 99.0 (80.7) | - |
| table per object | 0 | no index | - | 1.09 | 11.1 (8.67) | 10.6 (8.12) | 31.4 (26.7) | 10.9 (7.85) | 5.45 (4.32) |
| table per object | 7 | right after the build | 134 | 2.71 | 61.3 (27.6) | 61.9 (15.9) | 115 (93.3) | 15.2 (12.2) | - |
| table per object | 7 | after 300 s idle | - | 2.49 | 8.92 (6.95) | 8.40 (6.43) | 50.8 (33.4) | 10.7 (6.08) | 6.25 (4.48) |
| table per object | 20 | right after the build | 228 | 4.95 | 102 (52.0) | 23.6 (19.7) | 205 (182) | 19.1 (14.2) | - |
| table per object | 20 | after 300 s idle | - | 5.04 | 12.2 (8.61) | 8.82 (6.96) | 57.4 (52.2) | 8.15 (6.01) | - |
| table per object | 35 | right after the build | 294 | 7.87 | 56.8 (38.0) | 31.5 (22.8) | 380 (319) | 65.5 (17.0) | - |
| table per object | 35 | after 300 s idle | - | 7.92 | 18.9 (14.5) | 11.0 (7.47) | 164 (87.2) | 12.1 (7.32) | - |
| table per object | 50 | right after the build | 331 | 10.60 | 140 (45.4) | 34.1 (27.8) | 478 (366) | 47.7 (16.8) | - |
| table per object | 50 | after 300 s idle | - | 10.69 | 25.4 (15.6) | 16.1 (9.90) | 243 (120) | 11.0 (7.17) | - |
