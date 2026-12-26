# The engine on SurrealDB 4.0.1 (WP-069, measured 2026-11-21)

A measuring package: nothing was built and no failing test was fixed. The engine, its tests and the three
oracles were run on `surrealdb = "=4.0.1"` in a scratch way - the pin change and the lock file were **never
committed**; this file and `crates/crm-store/tests/changefeed_probe.rs` are what the package commits. The pin on
`eck` is still `=4.0.0`. Debug build on Windows, `kv-mem` and `kv-surrealkv` (the engine the service runs on).
Everything below was run unless a line says "not exercised".

**Result in one paragraph.** Every test passes (crm-store 96, crm-exec 66, crm-import 28, crm-gateway 126, the
pure crates 1,417; 0 failed; 1 ignored in crm-store and 1 in crm-exec, both ignored in the source), the three oracles give exactly the
4.0.0 numbers (state 93/0, records 392/92/0, twin writes 593/564/29/0), the 980 recorded writes give 0 different,
a store written by 4.0.0 opens, reads, writes and reopens under 4.0.1 (the engine logs one INFO line, "Datastore version advanced from=4.0.0 to=4.0.1", and advances a version mark in the store), and a change
feed on a record table puts a record and its event under one versionstamp. No difference in behaviour between
4.0.0 and 4.0.1 was seen in anything the package ran; the one difference seen is the engine's version mark (section 7).

## 1. The lock file

`eck/Cargo.toml`: one line, `surrealdb = { version = "=4.0.0", ... }` -> `"=4.0.1"` (the features are unchanged).
`cargo update -p surrealdb --precise 4.0.1` moved **26 crates, and only these**, each from 4.0.0 to 4.0.1 (a new
version and a new checksum; no other crate, no added or removed crate, no dependency edge changed):
`surrealdb`, `surrealdb-catalog`, `surrealdb-cnf`, `surrealdb-collections`, `surrealdb-common`, `surrealdb-core`,
`surrealdb-datastore`, `surrealdb-engine-api`, `surrealdb-engine-local`, `surrealdb-expr`, `surrealdb-iam`,
`surrealdb-idx`, `surrealdb-keyspace-macro`, `surrealdb-kvs`, `surrealdb-kvs-any`, `surrealdb-kvs-mem`,
`surrealdb-kvs-surrealkv`, `surrealdb-observe`, `surrealdb-parse-common`, `surrealdb-parser-next`, `surrealdb-rpc`,
`surrealdb-runtime`, `surrealdb-stored-derive`, `surrealdb-strand`, `surrealdb-types`, `surrealdb-types-derive`.
(`surrealkv` itself, `tokio`, `serde` and the rest stayed at the lock file's versions.) The diff of the lock file
is 52 lines in and 52 out; nothing in it but those versions and checksums.

Build cost: the engine compiles once per feature set cargo sees (a `-p` selection with other dev-dependencies is a
different set): three full engine builds happened (`crm-store` tests, `crm-gateway` + `crm-import` binaries, `crm-exec`
tests; the tests of `crm-gateway` and `crm-import` reused the second). The gateway and importer build took 20 min with
three jobs; each engine build is about 2 GB of target; the whole debug target directory was about 6 GB at its largest.

## 2. The tests

`cargo test -p <crate> --no-fail-fast`, in the brief's order (`crm-gateway` and `crm-import` in one call so that one
engine build serves both). Per binary the counts are in the logs of the run; per crate:

| crate | passed | failed | ignored | note |
|---|---|---|---|---|
| `crm-store` | 96 (unit 12, `auth` 14, `confinement` 18, `mark` 9, `store` 43) | 0 | 1 | the ignored one is `refused_statement` (known: a syntax error fails the whole call, `surrealdb-4-observed.md`); the two probes of this package are `#[ignore]`d too and come to 3 ignored after this commit |
| `crm-exec` | 66 (unit 2, `exec` 46, `phone_golden` 2, `write` 16) | 0 | 1 | the ignored one was not examined |
| `crm-import` | 28 (unit 12, `import` 14, `state` 2) | 0 | 0 | |
| `crm-gateway` | 126 (unit 54, `commands` 1, `frontend` 5, `identity` 13, `native` 18, `proxy` 14, `record` 11, `state` 5, `writes` 5) | 0 | 0 | |
| pure crates (`crm-collate`, `crm-state`, `crm-auth`, `crm-perm`, `crm-core`, `crm-port`, `crm-pg`, `crm-difftest`) | 1,417 in 26 test binaries | 0 | 0 | none contains the engine |

No test failed, so there was nothing to compare against the 4.0.0 binaries. The `observed_*` tests, written so
that a database version that behaves differently fails them, all pass.

## 3. A store written by 4.0.0, opened by 4.0.1

`wp069-store` is a copy of `wp066-store` (written by the 4.0.0 gateway; the stale `LOCK` of the copy deleted).
Opened by the 4.0.1 gateway (native records, state, identity, writes):

- **What the engine logs about the store's version**: at its first open of a 4.0.0 store, one line at `INFO`:
  `surrealdb::core::kvs::migration: Datastore version advanced from=4.0.0 to=4.0.1`. So the engine keeps a version
  mark in the datastore and 4.0.1 **advances it on the first open that can write**. Nothing else: no migration steps,
  no warning, no error; the rest of the log is `Starting kvs store at relative path surrealkv://...`, the SurrealKV
  settings (value-log separation, memtable and block-cache sizes, sync mode: every transaction commit) and `Started
  surrealkv kvs store`. A second open by 4.0.1 logs no migration line at all (checked on a fresh copy, with the
  module at `trace`: first open the line above, second open nothing).
  **A trap seen on the way:** `eck-crm user list` (and the other local commands) set up no logging, so they advance
  the version mark silently; in this run the very first open of `wp069-store` was `user list`, and the gateway's own
  log of that store therefore has no migration line. The line above was seen on a second fresh copy opened by the
  gateway first.
- **Everything reads**: a signed-in record read (people 1,200, companies 599), a state read (`getRoles`), `currentUser`.
- **A write and its read-back**: `createCompany`, read back equal; destroyed afterwards (0 left).
- **Reopen**: the gateway stopped and started again on the same copy: opens with the same lines, the written record
  was still there (companies 599 -> 600), the counts of the other objects unchanged.
- The store was then taken through the re-import, the three oracles and the 980 recorded writes (below) by the 4.0.1
  engine, with no error in the gateway's log.
- **Extra, not asked (the way back, and it is not silent)**: after all that, a copy of the store as 4.0.1 left it (the
  gateway stopped cleanly) was opened by the **4.0.0** gateway. The 4.0.0 engine logs, at `WARN`: `A newer release last
  advanced this datastore; this release opens it. Running a mixed set of releases is not supported. stored=4.0.1
  running=4.0.0`, and at `INFO`: `Recorded that a release below the datastore's version opened it stored=4.0.1
  running=4.0.0` (so 4.0.0 writes a record of the downgrade into the store). It then works: `user list` reads all 1,005
  users; signed in, records read (people 1,200, companies 600 at that moment), state read, one write and its
  read-back, one destroy - all fine. The same copy opened again by 4.0.1 afterwards: no line, records read. One store,
  one clean stop, one run: it says a store written by 4.0.1 can be opened by 4.0.0 with a loud warning; it does not
  say that holds for every store or for one that 4.0.1 stopped uncleanly, and "not supported" is the engine's own
  word. (The fleet's rule is that databases are not rolled back; this is a data point, not a recommendation.)

## 4. The three oracles, and the large set (reference `127.0.0.1:3411`, native identity on)

Gateway: `wp069-gw.exe` on `127.0.0.1:3490` (native records, state, writes, identity; public origin
`http://127.0.0.1:3490` for the twin run; the replay tool starts its own gateway on the same port with its own origin,
as in WP-066), the store `wp069-store`. Before the first oracle `crm-import --objects workflowRun,timelineActivity`
(WORKPLAN rule 9): workflowRun 609 read, 0 created, 609 unchanged; timelineActivity 22,420 read, 1,363 created,
21,057 unchanged (466 requests, 612 s; the import mark rewritten: 39 objects, 46,539 records).
The reference was asked at most 28 requests a minute by the state and record tools and 45 by the twin tool.

| oracle | 4.0.1 (this package) | 4.0.0 (WP-066, `current-user.md` section 9) |
|---|---|---|
| state replay (`native-state-replay.mjs --b-key-file`) | **93 equal, 0 refused, 0 forwarded, 0 different** | 93 / 0 / 0 / 0 |
| record replay (`native-replay.mjs --identity`, 484 reads, signed in through the gateway) | **equal 392, unsupported 92, different 0, errors 0** | 392 / 92 / 0 |
| twin writes (`twin-write.mjs --sets many,seeded --objects person,company,task,note`, a key of ours issued under the name `eck-r1-test`) | **sent 593, equal 564, refused 29, different 0**; read-backs 261 records, equal 261; clean-up 16 destroy calls, **records left on either side 0** | 593 / 564 / 29 / 0; 261 equal; 16 destroys; 0 left |
| the large recorded set (`twin-write.mjs --sets recorded`, 980 steps) | **980 steps: sent 808, equal 653, refused 155 (by name), different 0**; 172 steps skipped (their record's create was refused); read-backs 625 records, equal 625; clean-up 42 destroy calls, **0 left on either side** | not comparable one to one: WP-053 ran `recorded,many,seeded` together (sent 1,198, equal 1,023, refused 175, different 0, skipped 233, read-backs 785 equal); WP-066 did not run `recorded` |

Refusals in the twin runs are the by-name ones of before (a unique-index violation named by a hash the store does not
hold, a foreign key named by a hash, a tiptap document that fails its schema, and so on); the counts of `many,seeded`
are identical to WP-066's, case by case. **There was no difference to triage**, so the 4.0.0 gateway was not run
against the reference for comparison. The recorded set was not run on 4.0.0 in this package. Failed sign-ins: 0.
Every session signed out; the reference was checked by the tools' own clean-up (0 records left after each run).

## 5. The behaviours of `surrealdb-4-observed.md`, one by one

"same" = a kept test of that behaviour passes on 4.0.1; "not exercised" = the line is from a throw-away probe of WP-030
or WP-047 with no kept test, and was not run again here (nothing was written for it: the package adds no code beyond the
two probes).

**The eight questions** - 1 null / absent: same (`observed_null_and_absent`). 2 key order: same (`observed_key_order`).
3 numbers: same (`observed_numbers`: the int / float / decimal forms, `1e+21`, `-0.0`, 2^64-1 as a decimal string).
4 look-alike strings, 1 MiB string: same (`observed_strings`). 5 empty containers: same (`observed_empty_containers`).
6 ORDER BY over null / absent / string: same (`observed_order_by_null`, including `ORDER BY` a path that is not in the
projection). 7 `<` / `>` on strings, null below strings: same (`observed_string_comparison`). 8 range over record ids:
same (`range`, and `events_after` through `sequence`).

**Forms that worked and did not** - the bound-string range form `type::record('t', $lo..$hi)`: same (`range`); the
literal range forms, the parse errors of `t:'a'..'b'`, `t:$lo..$hi`, `t:($lo)..($hi)`: not exercised. A native range
`RecordId` as a binding: same (`events_after`, `sequence`). `record::id(id) AS id` against plain `id`: same
(`create_and_read_back`, `range`). `SELECT ... FROM $ids` skipping missing ones, `UPDATE $r` on a missing record,
`SELECT * FROM $r` / `ONLY` for a missing record: used by `apply` and its read-back (the `t*` and `missing` tests pass), the
exact empty-result forms themselves not exercised. A table never defined is an error on read: same
(`observed_undefined_table`). `FLEXIBLE` placement and `null | object FLEXIBLE` in a SCHEMAFULL field: same (the schema
of the store is defined by it at every open; `null | object` refusing NONE: not exercised). `SELEC * FROM` parsing as a
multiplication: not exercised.

**Errors** - a failing statement is an error of its own index with the call `Ok`: same
(`refused_statement_at_run_time`). A syntax error fails the whole call: same (`refused_statement_parse_error`; the
ignored test 16 is still ignored for the same reason).

**Timeouts** - the client-side timeout returns `Timeout` and abandons the rest of the call: same (`timeout`, with its
control). The engine's own `query_timeout` failing the schema statements at 100 ms: not exercised (a WP-030 probe).

**Transactions and cost** - client transactions, a failed statement refusing the commit: same (`database_failure_mid_batch`,
`a_definition_takes_part_in_the_transaction`); `read_only()`: same (the confinement tests). The per-statement cost
ratio (100 separate creates against one `INSERT`): not exercised (a timing probe); `large_batch` (1,000 creates in one
batch) and `t10_large_batch_over_ten_objects` pass. `INSERT INTO t $rows` taking the id from the row: same
(`create_and_read_back`, `large_batch`).

**Runtime** - the 10 MiB worker stack: the tests run on such a runtime, none overflowed; whether 2 MiB threads still
overflow on 4.0.1: not exercised. A SurrealKV directory reopened keeps rows, events, origin and sequence: same
(`reopen`, `t8_reopen`, and the real store of section 3).

**Sessions and confinement (WP-045)** - all 18 tests of `confinement.rs` pass: a read-only transaction refuses every
write and DDL (`read_only_transaction_refuses_every_write`, `read_only_transaction_on_surrealkv`,
`viewer_inside_a_read_only_transaction`), the unconfined control writes
(`control_every_attempt_writes_for_the_unconfined_session`), one database only (`one_database_only`),
authentication on / off (`enabling_authentication`, `without_authentication_a_viewer_role_is_not_enforced`), the viewer
role and the record session being refused silently (`viewer_role_session_leaves_the_datastore_unchanged`,
`record_session_with_select_only_permissions`), table-level confinement (`table_level_confinement`), the non-harmless
reads (`reads_that_are_not_harmless`, `switches_for_the_reads_that_are_not_harmless`, `unbounded_select_over_a_large_table`,
including the `query_memory_max` and output-size lines), the failed sign-in on a clone of root (`failed_signin_on_a_clone_of_root`),
no capability making a session read-only (`no_capability_makes_a_session_read_only`), a computed field that writes being
refused (`read_only_transaction_and_a_computed_field_that_writes`). All: same. The cost of a read-only transaction
(`cost_of_a_read_only_transaction`, a timing, asserted only loosely): passes; the numbers were not compared.

**A table per object (WP-047)** - bound table names in `DEFINE`, `INSERT`, `INFO`, `type::table($t)` in `FROM` with the planner
using the indexes: same (`observed_bound_table_names`, `t6_index`). A write to an undefined table defining it: same
(`observed_bound_table_names`, `t1_first_write_defines_the_table`). A read of an undefined table an error, `INFO FOR TABLE ...
STRUCTURE` not: same (`observed_undefined_table`, `t2_ensure_object`). A definition inside a client transaction (commit /
cancel / failed statement): same (`a_definition_takes_part_in_the_transaction`, `t4_a_batch_across_three_objects`). One
`INSERT` per table in a `FOR` loop: same (`apply`; `t10`). `record::tb(id)`: same (`t3_same_id_in_two_objects`).
Building an index (`DEFINE INDEX ... CONCURRENTLY` returning at once, `building.status`, reading meanwhile by a scan,
writes meanwhile, ready afterwards): same (`index_build_state_and_reading_meanwhile`, `t6_index`, `t8_reopen`).
Identifiers as `data` path segments: same (`t7_hostile_paths`).

## 6. The two probes of the change feed (`crates/crm-store/tests/changefeed_probe.rs`, both `#[ignore]`d)

Run by name: `cargo test -p crm-store --test changefeed_probe -- --ignored --nocapture probe_one_transaction_one_versionstamp`
and `... probe_what_the_feed_costs`. On SurrealKV, 4.0.1.

**(a) One transaction, one versionstamp: YES, through the store's own write path.** The record table of an object and
`crm_event` are defined with `CHANGEFEED 1h` around the store (before it opens: the store defines its tables `IF NOT
EXISTS`, so the feed stands). Then the store's own `apply` writes batch 1 (three creates: three records and three events,
one transaction) and batch 2 (one create). `SHOW CHANGES FOR TABLE <record table> SINCE 0` and `... crm_event SINCE 0`:

- the entries that carry rows have **the same versionstamp on both tables** (`117655336598831104` for batch 1,
  `117655336604467200` for batch 2) and **the same size**: 3 changes under the batch-1 stamp on the record table and 3
  under the same stamp on the event table, 1 and 1 for batch 2. So a batch is one change set, and a record and its event
  are in the same one.
- Beside them, each table's feed has one entry of its own for the table definition (`define_table`), with a different
  stamp; on the record table it comes from `apply` defining the table in its own transaction (the stamps of the two
  definitions differ: `117655336478834688` and `117655336479424512`).
- A change is shaped `{"update": {"data": ..., "id": "<table>:\`<uuid>\`", "rev": 1, "workspace": "..."}}`: the whole
  row as written, and **a create is reported as `update`**, not `create` (the record is made by `INSERT`). A consumer
  cannot tell a create from an update by the kind of the change; it has `rev`.
- `SINCE 0` worked on SurrealKV; the versionstamps are 64-bit numbers that grow with commit time.

**(b) The cost: none measurable on a create or on a batch of sixty**, within the noise of the runs. A fresh SurrealKV store
per measurement, the table with seven indexes (`name.firstName`, `name.lastName`, `city`, `createdAt`, `updatedAt`,
`email`, `position`; all `Ready` before the clock starts), 400 single `apply` calls of one create, then 10 `apply` calls of sixty
creates, the same records in every run; three runs of each variant, variants interleaved; the store's real write path (a
record, its event and the meta row in one transaction, fsync on every commit). The four variants: no feed; `CHANGEFEED 1h` on
the record table; `CHANGEFEED 1h INCLUDE ORIGINAL` on the record table; `CHANGEFEED 1h` on the record table **and** on
`crm_event`.

Debug build (the ratio is what is asked for; a create is about 75 ms here because of the debug build, the seven indexes
and the sync on commit - the 10 ms bar is for release):

| variant | create, median of 3 (ms) | ratio | batch of 60, median of 3 (ms) | ratio |
|---|---|---|---|---|
| no feed | 75.5 | 1.00 | 216 | 1.00 |
| `CHANGEFEED 1h` | 76.4 | 1.01 | 229 | 1.06 |
| `CHANGEFEED 1h INCLUDE ORIGINAL` | 77.1 | 1.02 | 225 | 1.04 |
| `CHANGEFEED 1h` on record + event table | 74.2 | 0.98 | 237 | 1.10 |

All twelve runs (ms per create): no feed 77.6 / 75.5 / 73.1; `CHANGEFEED` 76.4 / 84.6 / 73.6; `INCLUDE ORIGINAL`
84.2 / 77.1 / 76.3; both tables 74.2 / 76.8 / 74.2. The spread between runs of one variant (about 10%) is as large as
the difference between variants, so the honest reading is "no create cost visible; a batch of sixty between 0 and 10%
dearer". Nothing was asserted about time.

**Release measurement: skipped at the supervisor's word; the debug ratios stand.** (A release build of the probe was started
after the debug runs, because C: had 12 GB or more free; it did not finish (the build ended with exit 127 while compiling the first workspace crate, before any probe ran;
the supervisor then cancelled the measurement) and its directory was deleted. So no number exists here against the bars of 10 ms for a create and about 50 ms for a batch of sixty.)

## 7. Differences between 4.0.0 and 4.0.1

One, and it is the engine's bookkeeping, not data or behaviour: **the datastore carries a version mark** (module
`surrealdb::core::kvs::migration`). 4.0.1 opening a store marked 4.0.0 advances it and logs `Datastore version advanced
from=4.0.0 to=4.0.1` (INFO, first writable open only). 4.0.0 opening a store marked 4.0.1 warns that "running a mixed
set of releases is not supported" and records that a lower release opened it, then works (section 3). Triage: on the
version line itself - the 4.0.0 engine has the code that reads the mark, the 4.0.1 engine advances it; no test, oracle
or checklist line was affected. What it means for the fleet: a node whose store was opened by 4.0.1 (even by `eck-crm
user list`, silently) is marked 4.0.1; moving it back works but logs the warning and is not supported by the engine.

In everything else none: no test result, no oracle number, no other logged line, no behaviour of the checklist
differs. What was **not** compared and could differ: the cost of a read-only transaction and the per-statement costs
(timings, not asserted), memory use and idle CPU of the engine over hours, the behaviour of 4.0.1 on a store that
the fleet's own nodes hold (these are 4.0.0-written copies of the demonstration store, not the fleet's data), the
`INFO` and explain texts the code does not read, and everything the engine does that this code never calls
(a differing plan is only seen where a test or an oracle asserts it).

## 8. What moving the pin would take

For this repository: one line in `eck/Cargo.toml` (`=4.0.0` -> `=4.0.1`) and the regenerated `Cargo.lock` (26
`surrealdb-*` crates, nothing else, as in section 1); no source change was needed for the code to build and every test to
pass. The text that says "4.0.0" should follow: `crates/crm-store/tests/store.rs` (header and four comments),
`tests/mark.rs`, `tests/confinement.rs`, `tests/auth.rs`, `src/standalone.rs` (one doc line), `crates/crm-bench/src/onetable.rs`,
`docs/notes/surrealdb-4-observed.md` (its title and header say 4.0.0 on purpose: it describes what was SEEN on 4.0.0; a new
line "re-run on 4.0.1: same, WP-069" is better than a rewrite), and the packages' text. A store written by 4.0.0 needs
nothing done to it (section 3: no migration step; the engine advances its version mark at the first writable open and logs one INFO line - after that a 4.0.0 binary opening the store warns that a mixed set of releases is not supported); the gateway and importer binaries of a node are
rebuilt, and a node's store keeps working through the swap. The engine rebuilds from scratch (about 20 minutes per
engine feature set with three jobs, about 2 GB of target each). Not decided here and not measured: the fleet's own
rollout order, whether a node should be restarted by hand or by its own update channel, and anything about the 4.0.1 release
notes (they were not read; the claim of this note is only what the runs showed).

## Reported by the session that works on the WMS (2026-11-21), not yet checked against our store

Measured there on 4.0.1, the same on `mem://` and on-disk SurrealKV, while building an idempotency ledger:

- A `CREATE` of a record that exists, inside `BEGIN ... COMMIT`, fails the whole transaction (`AlreadyExists`, nothing
  applied). `INSERT IGNORE` does not fail - the transaction goes on. `THROW` rolls everything back.
- Four concurrent transactions on one record: exactly one commits; the others get `TransactionConflict` at `COMMIT`
  ("This transaction can be retried").
- **Through the Rust SDK the `.await` of such a query never returns `Err`**: every failure sits in the response, per
  statement, and `check()` returns statement 1's "not executed due to a failed transaction", never the cause; the cause
  is read with `take_errors()`.

Follow-up for this engine: re-read every multi-statement transaction of `crm-store` against the last point - a failure
is still seen as a failure by `check()`, but any place that classifies the error (a conflict to retry against a real
fault) must read the per-statement errors. The race tests of the identity store pass on 4.0.1, so the single-use
writes are right; the classification elsewhere was not re-read.

## Change feeds on 4.0.1, measured by the WMS session (2026-11-22)

Release build, on disk (SurrealDB 4.0.1, surrealkv 1.3.0); the probe and its numbers are in the WMS repository
(`.collab/change-feed/probes-2026-11-22.md`). Not run here; taken as the design constraints of this engine's feed.

- **Never `DEFINE DATABASE ... CHANGEFEED`**: a database-level feed records every table. A feed is an option of one
  table (`ALTER TABLE t CHANGEFEED d`) and of nothing else; `SHOW CHANGES FOR DATABASE` then gives one change set per
  transaction and leaves the other tables out.
- **Large values on a feed table cost space that does not come back.** The feed stores the whole row; large values go
  to the value log, and that space was not reclaimed after retention pruned every entry, nor after
  `ALTER DATABASE COMPACT`. Small rows were reclaimed completely. For the record tables (`crm_r_<32 hex>`): a
  rich-text or JSON column must not sit on a feed table - a side table off the feed, or no feed.
- **A restore from an older copy is not visible from inside the store**: old stamps answer an empty result with no
  error, new writes get higher stamps. A consumer's cursor carries the engine stamp of its own entry and is checked
  against the log's entry at that position.
- `LIMIT` on `SHOW CHANGES` counts transactions: a page never ends inside one, and an update-many is one page of any
  size.
- `SINCE <cursor>` is inclusive. The rule: the first set must be the cursor's own and is skipped; if it is missing,
  the cursor was pruned. `cursor + 1` can never notice a gap.
- Write cost of a feed: about +32 % for single-row transactions, about +100 % per row inside 20-row transactions.

## Short reads (WP-101, 2026-12-25)

A read of a whole range on SurrealKV, without `LIMIT`, sometimes returned only the first rows, with no error, when other reads were open in the
same process: 256 of 4,061 state entities in a test under load. Known upstream as surrealdb#7765 (open; 4.0.1, 4.0.2, 4.1.x and the main branch). Cause, numbers and this mend
were reported there on 2026-12-25: <https://github.com/surrealdb/surrealdb/issues/7765#issuecomment-8075568498>. The fewer cores the engine sees, the likelier it is: 17 of 166 whole
reads with 3 (our quota on the server), 0 of 434 with 8 and up to 32 small readers. A green `tests/short_read.rs` says something with 2 to 4 cores only.

**Cause** (`surrealdb-core/src/exec/vm/read_ahead.rs`). After its first chunk a scan may leave the reading to a task of its own while at most half
as many scans are open as there are cores. That task asks again before each page and, when no core is spare any more, hands the page it holds back
with the mark "read on yourself". `ChunkSource::for_each` honours the mark. `ChunkSource::direct`, which had just started the task itself, dropped
it: an empty page became a chunk of 0 rows, and a chunk of 0 rows is the end of a range. So a scan can end at any border of a chunk: 256, 756, 3256.

**Mend** (`patches/surrealdb-core-4.0.1.patch`): the task is started in `for_each`, before the branch that honours the mark. No setting avoids the
fault: `scan_read_ahead` is fixed to `true` for SurrealKV.

**Measured** with `crates/crm-store/tests/short_read.rs` (4,000 rows read whole, beside six tasks that read a table of 5 rows, debug build, three cores):

| engine | whole reads | short |
|---|---|---|
| as published | 166 | 17 |
| patched | 428 | 0 |

Before the patch only the reads of the state were safe: `read_state` compares the rows with the counts of the mark and refuses. A list, a sum or a
group-by that read a whole table could have been short without a sign. When the engine's version is raised: look whether the issue is closed, and run
the test on the engine as published before the patch is dropped.
