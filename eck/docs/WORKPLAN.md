# Work plan

The design is in `eck/docs/ARCHITECTURE.md`; read it before any work package.
This file says how work is cut, who does which part, and what is open.

The plan was re-cut twice on 2026-11-18, following ARCHITECTURE versions 2
and 3: records in SurrealDB, then no Node, Postgres or Redis in production
and a separate track for reaching stock Twenty's users. The phases below are
those of ARCHITECTURE section 13.

## How work is cut

Work is cut into **work packages**, one file each under `eck/docs/wp/`. A
package has one objective, names every file its executor needs to read, and
ends in a command whose output decides whether it is done. Most of the code
is written by low-cost model workers (GLM-5.3), so a package is sized for
them:

- **one module per package**, roughly 400 lines of code plus its tests;
- **the design is in the package**, as signatures and rules. A package that
  needs a design decision is not ready to be handed out;
- **the oracle is a command**, not a judgement: `cargo test` for pure code,
  executed queries for anything that emits SurrealQL, the differential tester
  for anything that must match the reference.

## Who does what

| Role | Does | Does not |
|---|---|---|
| **Supervisor** (the flagship session) | Architecture; writing and sizing packages; reviewing `crm-auth`, the classifier's refuse-or-forward rules and the storage boundary; switching a capability on in `eck/compat/capabilities.toml`; anything touching licensing | Write module code that a package could specify |
| **Driver** (a tool-using worker session) | Takes one package: gets the code written, applies it, runs the acceptance command, feeds failures back, reports | Change a package's specification, the architecture, or a capability's switch |
| **Code worker** (GLM-5.3) | Writes the module and its tests from the package and the files it names | Decide design; touch files the package does not list |

Two ways of running a code worker are in use, and a package must work with
both:

- **One-shot** (`glm_zai_backend`): the worker has no tools. It receives the
  package text as its instruction and the package's "Read first" files as
  context, and returns file contents. It cannot run or look up anything, so
  it sees only what the package names. The driver applies the result and runs
  the acceptance command; on failure it sends the compiler or test output
  back, at most three rounds.
  Measured on WP-001: with an output limit of 16,000 tokens the answer came
  back **empty** - the whole budget went before any file was written. With
  32,000 and one added line ("the files are small, start writing them
  promptly") the first answer passed acceptance unchanged. So: ask for at
  least 32,000 output tokens, keep that line, have every file returned in
  full under a `=== FILE: <path> ===` header, and read an empty answer as an
  exhausted budget, not as a failed package.
  Measured again on WP-010, a package with many rules: the first answer was
  empty even at 48,000 tokens. What fixed it was telling the worker, word
  for word, "Do not deliberate and do not check the test rows by hand before
  writing. Start writing the files immediately." Put that line in every
  call, and do not count an empty answer as a correction round.
  And on WP-020: the worker cannot see a dependency's source, so it guesses
  its API - it invented the GraphQL parser's syntax-tree types, and it did
  not know the parser has a function for the conversion the package asked
  for, so it leaked memory instead. When a package builds on a third-party
  crate, put the relevant source file from the cargo registry, or a short
  description of the types and functions to use, among the files the worker
  receives.
  And on WP-002: the worker's service can be unavailable. One driver made six
  calls in over two hours and received no file - a rate-limit refusal (four
  drivers shared one key), three calls that hung for thirty minutes each with
  no progress signal, an empty answer, a connection error. A hung call cannot
  be told from a slow one. So: after two calls that fail for a reason other
  than an empty answer, the driver stops and reports; the package goes to a
  stronger worker instead of waiting for the service.
  And on WP-005, the same again: three calls, thirty minutes each, nothing
  returned - an hour and a half lost before the driver wrote the package
  itself in a quarter of that. The rule is therefore tightened: **one** hung
  call (no answer within ten minutes, if the driver can cut it off; otherwise
  the tool's own limit) and the driver writes the code itself. On the same
  evening a call for WP-031 answered at once and its code passed twenty
  tests unchanged, so the service is worth one try, never three.
- **Agentic** (a GLM session with file and shell tools): the worker does the
  apply-run-fix loop itself.

**Escalation.** If three rounds do not pass acceptance, the driver stops and
reports the last failure. The package then goes, unchanged and with that
report attached, to a stronger worker. If the stronger worker also fails, the
package is wrong - it hides a design decision - and returns to the
supervisor.

**Sonnet first again** (owner, 2026-11-24, after the account's weekly limit stopped all work for a night: "мы опять экономим, давай опусы только когда соннет не справился"): a Sonnet worker executes every package against its oracle; an Opus worker only after a Sonnet attempt has failed. The reviewer council below stays (it runs on other providers' plans). The paragraph that follows was the rule from 2026-11-22 to 2026-11-24.

**Quality first; the worker is chosen by the task** (owner, 2026-11-22: "забудь
за соннеты, используй то что говорит тебе С3 правило, у нас достаточно токенов,
сейчас главное это качество"). This replaces "cheapest worker first" and "Opus
only after a Sonnet attempt has failed" in the paragraphs below, which are kept
as the record of why they were tried. From now on:

- An **Opus worker** writes engine code that needs judgment: novel code, a bug
  across crates, a build-and-fix loop. A **Sonnet worker** takes only
  well-specified execution to a pattern (an observation run to a brief, tests
  to an existing pattern, a document); a Haiku worker only read-only recon.
- The council of the reviewer bridge (C3) is used as its rules say: framing
  and decisions of a package go to a panel, the core contract and the
  acceptance of a package to the standing reviewer, a diff on the security
  boundary to a diff review. The supervisor verifies every finding himself,
  records it and rates the consultation. A package is not "done" on the
  supervisor's own review alone.
- A reviewer reads only `eck/` (a sparse working copy without `packages/`):
  the rule on Enterprise-licensed files binds reviewers as it binds workers.

**GLM is off the project** (owner, 2026-11-19: "делаем без глм"). What the night's
numbers showed: reviewing, making golden data for and repairing twenty small
modules it ported cost more Sonnet tokens than a whole package written by a
Sonnet worker with an oracle; of thirteen modules in its second batch four
were right; it skipped both required fixes; its quota stopped it for hours;
and through the one-shot bridge two packages got no answer at all. Code is
now written by Sonnet workers against an oracle (the reference server, the
recorded corpus, golden data from upstream's own code); the supervisor
reviews the diff of anything on the security boundary; an Opus worker is the
escalation after a Sonnet attempt has failed. The paragraphs below about the
one-shot code worker are kept as the record of why.

**Cheapest worker first** (owner, 2026-11-18, later the same day: use GLM and
Sonnet to the maximum; tokens are to be saved). Code is written by GLM-5.3
through a Sonnet driver. What GLM cannot do - experiments, measurements,
browser work, a driver's own fallback code - is a Sonnet worker's. An Opus
worker is the escalation after a Sonnet attempt has failed, not a first
choice; "stronger worker" in a package's header now means Sonnet first. The
supervisor reviews the diff of anything on the security boundary instead of
assigning it to a dearer worker.

**Stronger workers are available and meant to be used** (owner, 2026-11-18:
anything important may be fixed with our Opus and Sonnet workers). GLM does
the bulk; a stronger worker takes a package when GLM has failed it, when the
package is marked for one, and for jobs GLM is never given: checking a
specification against upstream source before it is handed out, and anything
in `crm-auth`, the classifier's refuse-or-forward rules, or the storage
boundary.

**A specification is verified before it is implemented.** The code worker's
tests come from the package text, so a wrong rule in the text yields wrong
code that passes. Before a package derived from upstream behaviour becomes
`ready`, a stronger worker that did not write it checks each rule against
upstream source, and each literal test vector is produced by running
upstream's own code or library, not by reasoning about it. (The first such
check, on three packages, found five real errors.)

**SurrealQL is verified by running it.** A package that emits SurrealQL has
tests that execute the statements against a real in-memory SurrealDB and
compare results; comparing query strings proves nothing about what the
database does with them. `crm-core` never links the database crate - it
produces statements as text and bindings - so its own tests stay fast. The
executed tests live in `crm-store`. That crate takes minutes and several
gigabytes to compile: run it with `CARGO_BUILD_JOBS=2`, and on the build
machine when the development machine is short of memory.

**Rules that hold for every package**

1. Create and change files only under `eck/`. Run
   `eck/scripts/check-fork-diff.sh` before reporting.
2. Never open a file marked `/* @license Enterprise */` as a reference. If
   the behaviour you need is only there, report that and stop.
3. "I do not know what upstream does here" is answered by returning an
   explicit `Unsupported` outcome (ARCHITECTURE D4), never by a guess and
   never by forwarding a record request to Node.
4. One package, one branch `eck-wp/<id>-<slug>`, cut from `eck`. Commit there.
   Do not merge and do not push.
5. Report in this shape: files changed; the acceptance command and its actual
   output; what you could not do; anything in the package that turned out to
   be wrong.
6. A worker does the work itself. It does not start sub-agents or hand parts
   of a package to other models. (2026-11-19: a Sonnet worker given sixteen
   queue items passed eleven of them to four Opus workers and committed their
   code on the strength of their reports and a green build - against the
   owner's instruction on cost, and unreviewed. The brief had not forbidden
   it; every brief now does.)
7. A worker removes only what it created in its own session and can name.
   Anything else that looks stray - a directory, a file, a process - is
   reported, not deleted. (2026-11-19: a worker deleted `C:\c`, taking it for
   its own misplaced output; it held another session's index and cannot be
   restored.)
8. Two workers that build the same crates do not share a target directory.
   (2026-11-19: with one shared directory, one worker's build replaced the
   other's `eck-crm.exe` and reused stale artifacts of `crm-core`; the oracle
   then ran against the wrong binary until the worker noticed.) A package on
   a crate of its own gets its own small target directory; of two packages
   that need the database engine built, one waits for the other.
9. An oracle run is compared with an import taken **after** the last write to
   the reference. Twin writes and probes move it (people, workflow runs,
   timeline entries); a replay against an older import shows drift that
   looks like differences.

## Package template

```
# WP-NNN  <title>
Phase: <n>    Depends on: <ids or none>    Executor: <code worker | driver | stronger worker | supervisor>

## Objective        one sentence
## Read first       every file the executor needs, nothing else
## Deliverable      files to create or change
## Specification    signatures, rules, edge cases
## Acceptance       command(s) and the expected result
## Out of scope     what a keen worker would add and must not
```

## Packages

Status values: `ready` (can be handed out), `blocked` (says on what),
`drafting` (specification not complete), `done`.

### Phase 0 - foundation

| Id | Title | Depends on | Executor | Status |
|---|---|---|---|---|
| WP-001 | Cargo workspace skeleton | - | code worker | done 2026-11-18 (`7e9260b07d`) |
| WP-002 | Transparent reverse proxy (development mode's forwarding) | 001 | stronger worker (escalated 2026-11-18: the code worker's service returned nothing in six calls) | done 2026-11-18 (`a90ef04310`; 14 integration and 5 unit tests; a deliberately buffering build fails the two streaming tests) |
| WP-003 | Reference stack | - | supervisor (it runs on a server) | done 2026-11-18: runs and is seeded (`eck/stack/`). Open: whether two seeds give identical records; switching to v2.60.0 when its image is published |
| WP-004 | Contract snapshot script, including the export of standard objects as data | 003 | driver | ready (needs the SSH tunnel to the stack) |
| WP-005 | Request recorder | 002 | code worker | done 2026-11-18 (`e1cf66c39b`; 10 recorder tests beside the 14 proxy tests). Written by the Sonnet driver: three GLM calls each hung for thirty minutes. Recording has its own `RecordConfig` and `router_with_recorder`, so the proxy's tests stay untouched |
| WP-008 | Field types observed on the reference: what goes in and comes out, per type | 003 | driver | done 2026-11-18 (`4efac9c8b6`; 306 recorded requests; `eck/docs/upstream/08`, with the Postgres side added by the supervisor) |
| WP-006 | Differential tester | 001 | code worker | done 2026-11-18 (`773aee2346` + `071ab4b499`; 22 unit and 3 end-to-end tests) |
| WP-007 | Record the first corpus | 003, 005 | driver | done 2026-11-19 (`e472e53f3a`; 1,078 recorded requests in five scripted sessions; replayed against the reference and the proxy: 807 equal, 0 different, twice). Phase 0 is proven. `eck/docs/notes/first-corpus-observed.md` says what the frontend sends: tables page by `limit` and `offset`, not by cursor. The recorder had been writing tokens and a password - fixed, redacted, tested |

### Phase 1 - the store

| Id | Title | Depends on | Executor | Status |
|---|---|---|---|---|
| WP-010 | Metadata model and naming rules (no I/O) | 001 | code worker | done 2026-11-18 (`96885d6d61`; 28 tests) |
| WP-030 | Storage interface, the standalone implementation, `crm_record` and the event log | 001 | stronger worker | done 2026-11-18 (`21b3557d34`; 27 executed tests and one ignored: a syntax error fails the whole call, so no statement index can be given). What the database was seen to do is in `eck/docs/notes/surrealdb-4-observed.md` - every package of phase 2 reads it first |
| WP-045 | Experiment: can the database itself confine a session (read-only; one database; some tables) | 030 | Sonnet worker | done 2026-11-19 (`045107595d`; 18 experiments kept as tests). `read` now runs in a read-only transaction, which refuses every write tried; it costs about 0.4 ms. A database-level user of an authenticated datastore cannot leave its database; a record-access session with table permissions can be held to three tables. Not bounded by the database: the size of a `SELECT` without a limit, and `SLEEP` - the compiler always limits, the store always times out |
| WP-031 | The stored document: canonical form of `data`, and what the API shows of it | 010, 008 | code worker | done 2026-11-18 (`7589edd6e3`; 100 unit tests in the crate and 3 fixture tests against the recorded answers; GLM's first answer passed its 20 tests with four mechanical repairs) |
| WP-041 | Importer: a Twenty workspace - definitions and records - into our store, over Twenty's API | 031, 047 | Sonnet worker | done 2026-11-19 (`dec4aca557` + `d37645fc51`). The reference's workspace is in our store: 39 objects, 40,215 records, 97 MiB, 12 minutes at 60 requests a minute; **every record compared with what Twenty shows - no difference** after three rules of the stored document were amended from the first run (`eck/docs/notes/import-observed.md`). Nine system objects are not readable with an API key |
| WP-043 | Measure one table: pages, filters, counts and writes at 100,000 and 1,000,000 records, against bars set beforehand | 030 | Sonnet worker | done 2026-11-19 (`eck/docs/notes/one-table-measured.md`). **Without an index the first page misses its bar 22 to 52 times over; with a composite index per ordering it takes 5 to 7 ms at both sizes.** Every index holds an entry for every row of every object. D2 is open until WP-046 |
| WP-046 | One table against a table per object, with 7, 20 and 50 indexes | 043, 045 | Sonnet worker | done 2026-11-19 (`eck/docs/notes/table-per-object-measured.md`). Reads are alike; at 1,000,000 the one table misses the write bars from twenty indexes on, a table per object meets them at fifty. **D2 is changed to a table per object** |
| WP-047 | The store moves to a table per object: keys, `apply`, definitions of tables and indexes | 046 | Sonnet worker, supervisor review | done 2026-11-19 (`a943ca766e`; 43 store tests, 18 confinement tests). Table names are bound, never formatted; the only formatted text is an index's column list, after an identifier check. A table definition takes part in the transaction, so a failed batch leaves no table. Indexes build concurrently and a query scans meanwhile. Open: a create does not check that the object belongs to the key's workspace (the store does not know which workspace an object is in); object tables carry no permissions for a record-access session |

WP-043 is early on purpose: if one table does not perform, ARCHITECTURE D2
changes, and it is cheaper to learn that before phase 2 is built on it.

### Phase 2 - records

| Id | Title | Depends on | Executor | Status |
|---|---|---|---|---|
| WP-020 | GraphQL operation classifier: serve, hand on, or refuse | 010 | code worker | done 2026-11-18 (`9773f57e41` + `771102d798`; 46 tests, one per table row) |
| WP-021 | Cursor codec | 001 | code worker | done 2026-11-18 (`95aa25f389`; 10 tests, vectors produced by running upstream's loop) |
| WP-032 | Filter compiler to SurrealQL, one package per operator family | 031 | code worker; executed tests | drafting |
| WP-033 | Ordering and keyset pagination to SurrealQL | 021, 032 | code worker; executed tests | drafting |
| WP-034 | Selection planner and result shaper | 031 | code worker | drafting |
| WP-035 | Write input: validation and normalisation per field type, position, actor | 031 | code worker | drafting |
| WP-036 | The first native reads: the People and Companies lists, counts and single records from our store, proved on the corpus (`eck/docs/wp/WP-036-first-native-reads.md`) | 020, 031, 041, 047, 007 | Sonnet worker, supervisor review | done 2026-11-19 (`93171b0f4b`; `eck/docs/notes/first-native-reads.md`). **Of the corpus's 354 requests for these six operations, 314 are answered from our store and equal the reference, 40 are refused by name, none differs**; 527 further crafted questions: 435 equal, 92 refused, none different. Twenty's own People table is served by Rust and SurrealDB. Refused: ordering or comparing text (Postgres sorts by the glibc collation `en_US.utf8`, our database by code points), to-many relations in a selection, cursors. Debug build, no index: a page 758 ms against the reference's 130 ms; **release build, still no index: 40 to 60 ms** for the same page (60 rows with their company and the total of 1,200), the reference through the tunnel 90 to 220 ms |
| WP-048 | Text order: the reference's collation (glibc 2.41, `en_US.utf8`) as a sort key - the pure crate `crm-collate`, 741,221 golden strings in 40 sets with no differing pair, the corpus's 18 text-ordered requests in order (`eck/docs/notes/text-collation.md`). Untried: texts longer than 64 code points | - | Sonnet worker | done |
| WP-053 | The executor orders by text through `crm-collate`: keys at read time for up to 50,000 matching records, a stable sort in Rust, the page read by record id. Corpus 392 equal / 92 refused / 0 different, twice - all 18 text-ordered requests answered; 246 whole orders compared with the reference, 232 equal, 14 refused by name, 0 different; U+0000 answered as the reference does; the import mark has a format number and native serving refuses an older store (`eck/docs/notes/text-ordering.md`) | 048, 037, 052 | Sonnet worker | done 2026-11-20 |
| WP-049 | To-many relations in a selection, ordering by a related record, the record page's queries (`eck/docs/notes/to-many-relations.md`): corpus 380 equal / 99 refused; the 5 differences are agent chat threads (WP-052) and drift of the reference | 036, 051 | Sonnet worker | done |
| WP-052 | What the import must know: two objects whose records depend on who asks (`agentChatThread`, `agentChatThreadParticipant`) are refused by name; an empty text is kept apart from null (WP-031's fourth amendment; the reference's filter and ordering rules for both); a fresh import of 44,943 records, verify 0 differences; corpus 374 equal / 110 refused / 0 different, twice (`eck/docs/notes/viewer-scope-and-empty-text.md`) | 049, 050, 037 | Sonnet worker | done |
| WP-050 | Native serving refuses a store that is not the import of its definitions | 036, 041 | Sonnet worker | done 2026-11-19 (`e7fd864258`). The importer leaves a mark (workspace, source, time, per object its record count and the fields the key was not shown); the gateway opens a store only if it exists and refuses to start without a matching mark. A missing directory, an empty one, one level too high, a foreign database - each refused, nothing created |
| WP-051 | Native reads for every imported object | 036, 050 | Sonnet worker | done 2026-11-19 (`adaf789d4d`; `eck/docs/notes/native-reads-all-objects.md`). **All 39 objects are served. Of the corpus's 484 record reads, 360 are answered from our store and equal, 124 refused by name, none differs; every one of the 40,215 records read back through the gateway equals the reference; 1,827 crafted questions: 1,567 equal, 260 refused, none different.** Found and fixed in general: JSON keys in Postgres's order, fields the import key is shown only a placeholder for (now withheld and refused), one float a unit off, the reference's UUID check. Still refused: to-many relations in a selection (92), text ordering (18), files with a signed URL (6), ordering by a related record's field (6) |
| WP-037 | Native writes: create, update, delete, restore, destroy - one and many - each with its event, proved by sending the same write to the reference and to us: 1,198 sent, 1,023 equal, 175 refused by name (146 of them rich text as Markdown), 0 different, twice (`eck/docs/notes/native-writes.md`). Not served: `upsert`, `mergeMany`, nested `create`; the caller is resolved by asking the reference (development mode) | 036, 047, 051, the porting queue | Sonnet worker | done |
| - | The porting queue: 56 pure functions of upstream's server in the crate `crm-port`, with upstream's own test cases and golden data from its real code | - | Sonnet workers (the first twenty items by GLM, then corrected) | done 2026-11-19 (merged `d7b4d37469`): 51 done, 5 partial, 1,086 tests; `eck/docs/GLM_LOG.md` section `QUEUE STATE`. Traits still without a production implementation: phone numbers, the Markdown lexer, HTML entities |
| WP-038 | Relations: nested selections, one query per level | 036 | stronger worker | drafting |
| WP-039 | Aggregates and group-by | 036 | code worker; executed tests | drafting |
| WP-042 | First full comparison against the reference | 007, 036-039 | driver | drafting |
| WP-044 | Development mode: fixed identity, forwarding, the two boundary lists | 002, 020 | stronger worker, supervisor review | drafting |

Four things the store's tests showed that every package below must be
written from (`eck/docs/notes/surrealdb-4-observed.md`): a comparison such as
`data.f < $x` also returns the rows where `f` is null or absent, so every
compiled filter guards against null explicitly; ascending order puts absent,
then null, then values, and descending is the exact reverse, so upstream's
four null-placement variants need an explicit sort key; objects come back
with their keys sorted, so the order of keys in an answer is made when the
answer is shaped; and the engine needs worker threads with a 10 MiB stack -
the service's runtime is built with that.

About WP-020: its `Forward` outcome means "not a record operation". In
development mode that request goes to the reference server; in production it
goes to our own handlers for static fields. Node-owned objects exist only in
development mode.

About WP-021: the *content* of a cursor is ours and the frontend treats it as
opaque, so matching upstream byte for byte is not required. The codec keeps
upstream's format anyway, and the differential tester ignores cursor values
by rule.

### Phases 3 and 4 - everything that is not a record (cut 2026-11-20)

Cut from the inventory `eck/docs/upstream/10-non-record-surface-observed.md`
(WP-060): 576 of the 1,078 recorded requests are not record operations, in 47
distinct operations, and every session begins with the same 24 of them before
the first list is asked for. The milestone these packages lead to: **the
stock frontend signs in and shows a table with no Node server behind the
gateway.**

The operations fall into six groups, and each group is one mechanism:

| Group | Operations (requests in the corpus) | Mechanism |
|---|---|---|
| Workspace state that is read | definitions with labels, icons and indexes; views; page layouts; navigation and command-menu items; applications and their components; channels (about 95) | imported through the metadata API into tables of their own, answered by projecting the stored documents through the selection, validated against a snapshot of the schema |
| Workspace state that is written | `UpdateView`, `UpdateViewField` and the rest of view editing (11 in the corpus) | one mutation at a time, each proved by a twin write on a scratch view |
| The caller | the sign-in exchange, `GetCurrentUser`, the caller's accounts, channels, sessions and permissions (about 150) | users, memberships, roles and sessions of our own; security code |
| Sinks and registries | page-view analytics, the live-update registrations (245) | answered as the reference does; live updates themselves are phase 5 |
| Computed from records | search, the three timelines, the agent-chat counts, the REST record API (about 40) | phase 5, after permissions |
| The application runtime | front components, logic functions, the token pair of an application (about 20) | with the reach (R3), since our own warehouse shell runs on it |

| ID | Title | Depends on | Executor | Status |
|---|---|---|---|---|
| WP-060 | The non-record surface observed: every operation, whether its answer changes, where it comes from, the start-up sequence (`eck/docs/upstream/10-non-record-surface-observed.md`) | 007 | Sonnet worker | done 2026-11-20 |
| WP-061 | What phases 3 and 4 are specified from: the schema of `/metadata` (161 queries, 307 mutations) and `/graphql` by introspection; a full-selection query per root field and its answer to a key and to a session (58 answer both alike, 20 only a session); sessions of three more callers recorded and compared (`eck/docs/upstream/11-schema-and-callers.md`). The demo user's role is "Object-restricted", not Admin; every seeded member signs in with the demo password | 060 | Sonnet worker | done 2026-11-20 |
| WP-062 | Workspace state imported as a normalised copy of what the metadata API answers (1,921 requests, 3,760 entities, verify 0 differences) and `/metadata` reads answered from it by projection, validated against the schema: all 93 state reads of the corpus equal, twice; 12 of the 24 start-up requests are now native; a forwarded mutation marks the copy stale (`eck/docs/notes/workspace-state.md`). Known limit: a write through `/rest/metadata` does not set the mark yet | 061, 050 | Sonnet worker | done 2026-11-20 |
| WP-063 | (folded into WP-062: the stored form is only proved by serving from it) | - | - | merged into 062 |
| WP-064a | What the reference does when a view is edited, observed (no engine work): the gestures of the table and board screens and their requests, each view mutation with its validation answers, side effects, what a write changes in the state reads and `collectionHashes`, what the event stream tells a second session, who may; only views the tool creates and destroys, with a before/after proof (`eck/docs/upstream/14-view-writes-observed.md`) | 067 | Sonnet worker | **done 2026-11-22** - 677 recordings, sixteen rules, twelve open points; the reference left with 7 soft-deleted rows no API can remove (one view and six children, invisible to every read; ids in `contract/v2.59.3/view-writes/state/soft-deleted-left.json`) |
| WP-064 | View editing: the seventeen view mutations the stock frontend sends (table and board), answered and refused as the reference does, each write one transaction with its collection hashes and its event, announced on the event stream to every session of the workspace, visible in `FindAllViews` and `FindMinimalMetadata`. WORKSPACE views only; UNLISTED views, calendar / list / widget views, view field groups, soft deletes and REST refused by name. Stage 1: the pure rule (`crm-views`) and the storage note, then a stop; stage 2: the engine, the twin, the browser run (`eck/docs/wp/WP-064-view-editing.md`) | 067, 064a | Sonnet worker per stage, supervisor review | in work: stage 1 done 2026-11-22 (`crm-views`, 564 recorded cases, 0 different, 175 refused by name); stage 2a done 2026-11-22 (view rows in `crm-state`, state format 2); stage 2b-1 done 2026-11-22 (the engine on format 2, the import with the REST lists: 756 view rows, no conflict among them, the oracles unchanged); stage 2b-2 done 2026-11-22 (the store's write checked against generation and revision, the seventeen mutations behind the gate, the frames to every stream; the twin against our gateway: 564 cases, 358 equal, 126 refused by name, 80 not compared, 0 different; two defects of the rule found and fixed; the oracles unchanged); stage 2b-3 done 2026-11-22 (the live twin of the 71-step gesture plan: answers 71/71, hashes 71/71, frames 70/71, the state reads equal but for the order of a view's children, decided not to be contract; what only the reference settles observed; an INDEX rename, icon and compact are overrides, one override left on the reference's "All Rockets"; the WP-067 twin writes 593/564/29/0); stage 2b-4 done 2026-11-22 (the order decision carried out in every comparison and in the importer; a fresh import into the new base `wp064-store2`: 756 view rows, 19 old conflicts, none among view rows, one order contradiction reported, and the importer now keeps a view's override; on that base: state replay 93/0/0/0, record replay 390/92/2, first boot 80 rows, twin 564/358/126/80/0, live twin against the reference 71 of 71 equal in answers, hashes, reads and 156 frame events, store-call net 4,645/2,658/0; the browser run of 12 gestures with a second session, no reload, every check true). Merged 2026-11-22 (`ea243827bd`); the demonstration runs this build (`demo/eck-crm-064.exe`, `demo-store-064`). **Not accepted: acceptance round 1 by four outside reviewers (2026-11-22, `eck/collab/wp-064/`) said HOLD** - with no upstream a root-fragment view mutation, a batch, or the stock `createOneField` marks the stored state stale and every state read is refused until a new import (reproduced); the native route does not require the observed document shape; an unknown commit outcome is not reconciled; no test has writers racing. **Stage 3 done 2026-11-23, merged `2982118be8`** (twelve parts A to L, each fix from a test that failed before it, and the mark read again after any commit error): record replay 390/92/2, twin 564/358/126/80/0, live twin 71 of 71, net 4,645/2,658/0, browser 12 gestures; the state replay is 88 of 93 until the next import (the five differ in hash tokens the stage's own runs moved on the reference); observed on the reference: a subscriber who may not read a view's object receives its events (`eck/docs/upstream/14-view-writes-observed.md`, rule 17); one session of the demo user left open on the reference by a failed tool start (it expires). **Acceptance round 2 (2026-11-23): two accept, two hold** - an invalid response selection was served and written (reproduced), a frame could leave after a cut that happens during the in-flight liveness check, the live twin's final proof passed a reorder. **Stage 4 done 2026-11-23, merged `13c6b51043`**: the response selection validated before the rule, an unparseable document that names a view mutation refused in both modes, no frame after the end also in flight, an overflowed stream cut at once, the live twin's proof on whole documents; final runs after a clean of every workspace crate: twin 564/358/126/80/0, browser 12 gestures, live twin 71 of 71 under the stricter proof. **Acceptance round 3 (2026-11-23): two accept, one hold, one reviewer out until 13:01** - every round-2 finding called resolved; left: the selection check did exponential work on a fragment graph with shared descendants, one empty keepalive could leave after the end, three small things. **Stage 5 done 2026-11-23, merged `08038b9b9c`**: the selection check memoised and the nesting depth bounded at 24, the keepalive under the same rule as a frame, names inside strings and comments not counted, the self-check's order; the supervisor's run: a doubling fragment chain answers in under a second at 10 to 22 levels and is refused by the depth bound at 30. **Acceptance round 4 (the reviewer who held): hold on three small things and one gate.** **Stage 6 done 2026-11-24, merged `03911f10f3`**: the scan of an unparseable document recovers at every line end, the first two chunks of a stream follow the rule, the self-check before the libraries' guards. **The gate is met: the state replay on the fresh base `wp070-store` with the merged build is 93 equal, 0 refused, 0 forwarded, 0 different** (the supervisor's run, 2026-11-23). **ACCEPTED 2026-11-24 by all four outside reviewers** (five rounds, four fix stages; `eck/collab/wp-064/state.md`). Follow-ups, none blocking: the no-upstream batch assertion of the line-end test should require the mutation's name; a subscription registered after a sign-out's sweep can still send its two empty opening chunks; a process or task that dies between the commit and the publication loses the live announcement; cross-process delivery and an import overlapping a write in a shared store; `CommitFault` behind a cargo feature; a maximum body size and nesting depth before a document is parsed. All work stood still from 2026-11-23 12:30 to 2026-11-24 09:00 (the account's usage limit). Two faults of the supervisor's own this night, both recorded in the note and in the briefs: two working copies built into one target directory for three hours (every result redone after a clean of the workspace crates), and two briefs named one gateway port (one twin ran three minutes against the other worker's store copy, which was discarded). Left open, each refused by name or recorded: the first override on an INDEX view (the stock frontend has no screen that renames one); the record query of a board (`opportunitiesGroupBy`), so every board shows its groups with placeholder cards that never load; on a second screen with the same view open a filter or a sort saved elsewhere shows as an unsaved difference (`Reset` / `Update view`) and its chip appears only after the view is entered again (the events arrive and equal the reference's; the reference's own behaviour in a browser is not compared); the gateway's death on Windows error 1450 under memory pressure |
| WP-065a | Identity, first half: the reference's sign-in exchange observed in 91 recorded cases (`eck/docs/upstream/12-sign-in-observed.md`) and the pure crate `crm-auth` - Argon2id passwords, secrets held only as SHA-256, single-use login tokens, sessions, the request check with the cross-site rule, API keys; 44 tests; the frontend reads nothing inside a token, so ours are opaque (`eck/docs/notes/identity.md`). Read line by line by the supervisor | 061 | Sonnet worker, supervisor review | done 2026-11-20 |
| WP-065b | Identity, second half: the tables behind an `AuthStore` (every write one transaction, the single-use writes as compare-and-set; four racing exchanges of one login token, one winner), `crm-import --identity` (1,005 users, 9 roles, verify 0 differences), the local commands, the gateway with `ECK_CRM_NATIVE_IDENTITY` - the exchange answered natively, every request to `/graphql` and `/metadata` gated, throttling, the development-mode bridge. Twin run of the exchange: 53 cases, 43 equal, 10 by design, 0 different; with a session of ours the record replay, the state replay and twin writes stay `different 0` (`eck/docs/notes/identity.md`). The supervisor read the gate, the operations, the bridge and the store's transactions; follow-ups are at the end of the notes | 065a, 062 | Sonnet worker, supervisor review | done 2026-11-20 |
| WP-066 | The rest of start-up, and the first boot without Node. `GetCurrentUser` composed natively (the permission rule of `crm-perm` reproduces the four recorded answers; 6 of 9 roles computed, 3 refused by name; twin for the four callers 0 different outside a named by-design list), the other caller operations (refused by name, empty answers behind switches that are off), the live-update stream as the reference opens it (capped, ended with its session), the frontend's files (strict paths, every escape attempt a test), our own client configuration. **The stock frontend served by the gateway with no reference configured signs the demo user in and shows the People table**: 2,352 requests, 20 refused by name, stopped 0 (`eck/docs/notes/first-boot-without-node.md`). Oracles with native identity on: state 93/0, records 392 equal / 92 refused / 0 different, twin writes 593 sent / 0 different. The supervisor read the permission rule, the file serving, the stream and the gate side; decisions and follow-ups at the end of `eck/docs/notes/current-user.md` | 062, 065b | Sonnet worker, supervisor review | done 2026-11-21 |
| WP-067 | Permissions enforced on records, as the reference was observed to enforce them: the enforcement table completed by observation for every imported system object; `crm-perm::enforce` (pure) - validation, then permission, then the row; whole-request refusals in the reference's words; unreadable and uneditable fields; the one silent shape; fail closed; the executor asks before the first store call; an API key's role; three stored values that only open doors to refused operations told off; the sign-in page's analytics call let through. The viewer-scoped objects stay refused by name (their row rule is not derived). Acceptance: the recorded cases offline, a twin per caller, the three oracles and the first boot with enforcement on (`eck/docs/wp/WP-067-permissions-enforced.md`) | 066, 067a | Sonnet worker, supervisor review | **done 2026-11-22** - offline twin per caller 4,168 cases: 2,518 equal, 1,500 refused by name, 150 not compared (no fixture row here), 0 different; the store-call net 4,645 cases, 0 wrong (a refused request touches no table); twin writes 593 sent, 564 equal, 29 by name, 0 different; first boot for the demo user and Guest. Two supervisor reviews, nine fixes (a restricted relation field was answered unchecked; a key is not a user on the blocklist; no answer of other text; no fixed-permission hook in a binary). Open: the per-request cost (28.5 ms median, debug build, no cache), the unsettled kinds, `connect` / `disconnect`, the 150 cells (`eck/docs/notes/permissions-enforced.md`, section 7) |
| WP-068 | (folded into WP-066: sinks, registries and the frontend's files are part of start-up) | - | - | merged into 066 |
| WP-069 | The engine on SurrealDB 4.0.1, measured: every test passes (crm-store 96, crm-exec 66, crm-import 28, crm-gateway 126, the pure crates 1,417); a store written by 4.0.0 opens, reads, writes and reopens (the engine advances a version mark on first open, silently when a local command opens it); the oracles are unchanged - state 93/0, records 392 equal / 92 refused / 0 different, twin writes 593 sent / 0 different, the large recorded write set 808 sent / 0 different; every behaviour of `surrealdb-4-observed.md` that has a kept test is the same, the rest are marked not exercised. Change feed on the store's own write path: a record and its event share one versionstamp; no visible cost on a create, at most a tenth on a batch of sixty (debug; the release measurement was cancelled to give the machine to another session). **The pin on `eck` moved to `=4.0.1` on 2026-11-21, the day the fleet did** (`eck/docs/notes/surrealdb-4.0.1.md`; comments and notes that still say 4.0.0 are listed there and follow with the next package that touches them) | 066 | Sonnet worker | done 2026-11-21 |
| WP-067a | What the reference ENFORCES, by observation only (its permission code is Enterprise-licensed and was never opened): 2,317 record cases as five callers, 184 on the viewer-scoped chat threads, 312 read-backs of refused writes (nothing left behind), and the stored workspace values that claim what this engine does not serve. Fourteen rules settled, ten things left open; the reference enforces less than it tells on the workflow objects and `workspaceMember` (`eck/docs/upstream/13-permissions-observed.md`, recordings in `eck/contract/v2.59.3/permissions/`). Left on the reference: one direct-message thread that no caller can delete | 066 | Sonnet worker | done 2026-11-21 |
| WP-070a | What the reference answers to a group-by record query (`<plural>GroupBy`, the query behind every board, a grouped table, the calendar and the charts), observed (no engine work, reads only): the gestures and their requests, the arguments and the answer type, the dimension value by field type, the order of groups and of the records inside one, limits, filters, aggregates per group, the validation answers, who may, how a record inside a group relates to the record list (`eck/docs/upstream/15-group-by-observed.md`) | 064 | Sonnet worker | **done 2026-11-22**, merged `420a69e314` - 790 recordings (reads only, nothing left on the reference), 36 rules, 708 answers a twin can compare (118 refusals word for word, 202 exact, 388 as sets of groups); a board sends one request for all its columns, ten records a group, `limit` is a number of groups; the reference does not validate a group-by document against its schema; a group's nodes are the list's nodes byte for byte; nine open points (`eck/docs/upstream/15-group-by-observed.md`, section 9). To be read by the panel that frames WP-070 |
| WP-070 | Group-by served natively: a board shows its cards, a grouped table its groups, each answered as the reference does and refused by name where the recordings do not settle it; permissions as WP-067 enforces them. Specification `eck/docs/wp/WP-070-group-by.md`, **framed 2026-11-23** by a panel of four outside reviewers (`eck/collab/wp-070/`): one read carries everything the answer needs of the object's rows and Rust groups, ranks and cuts (no second read: a card cannot appear in a column its own value contradicts); a cut that the given order does not decide is refused by name; the port parses and a gate keyed to recordings decides; the twin runs live, side by side, 763 cases by class, with a list that must be served | 070a, 064 | Sonnet worker, Opus on escalation (stage 1: Opus) | **stage 1 done 2026-11-24, merged `d9509c322b`**: the comparator pinned and the classification corrected (48 cases changed class); the fresh base `wp070-store` (39 objects, 47,264 records, the state, identity); group-by served for one SELECT or join-column dimension with `totalCount` and an exact `sum`, records by `position` from ONE read of the object's table, the undecided cut refused; the worker's runs: the live twin 24 frontend cases served and equal, 0 different of 763 (132 equal, 631 refused by name, by reason), state replay 93/0/0/0, record replay 392/92/0, store-call net 4,663/2,658/0. One decision of the specification does not hold as written: a group's cursor leaves `position` out when the node does not select it (refused by name until stage 2 settles the rule). **The merged tree verified 2026-11-24** by a separate run (every test of eight crates, fmt, clippy, state replay 93/0/0/0, record replay 392/92/0, view twin 564/358/126/80/0, group-by twin the 24 frontend cases equal and 0 different, store-call net 4,663/2,658/0, first boot 80 rows); the demonstration runs it (`demo/eck-crm-070a.exe`, `demo-store-070a`): **a board shows its cards**. The core-contract check (three reviewers): build on it after fixes. **Stage 1b done 2026-11-24, merged `89fc009084`**: the oracle made strict (every root, the full refusal envelope - for REST the gateway's own 404 refusal, strictly -, ties, cursors, a digest of everything read that never hides a difference, must-serve cases fail the run), the engine's read a projection with the byte budget, no self-contradiction (ask once more, then refuse), `sum` only where exact, join columns narrowed; the 24 frontend cases equal, 0 different of 763; the demonstration on this build (`demo/eck-crm-070b.exe`). Core-contract round 2: build on it after four small fixes. **Stage 2a done 2026-11-24, merged `64ec8440b1`**: those fixes, every dimension kind the stored form gives exactly, the order of groups, the other aggregates; live twin 0 different of 763, 342 equal (132 before), the 24 frontend cases equal; store-call net 4,663/2,665/0. **Stage 2b done 2026-11-24, merged `a800951ae2`**: dates and time zones (the reference's own zone list), several dimensions, other record orders; live twin 0 different, 471 of 763 equal. **Stage 2c done 2026-11-24, merged `3d5e903e58`**: the remaining validation sentences, the recorded lenient selections, the who cases; live twin 0 different, **519 of 763 equal** (stage 1: 132), the 24 frontend cases equal, 244 refused by name. **The acceptance of the package is with a panel of four reviewers** (k3.1-pro, grok-4.7, glm-5.3, deepseek; not the OpenAI ones, whose week another session needs). Left refused by decision: `viewId` naming a view, an `avg` whose quotient does not terminate, the undecided cut. The demonstration is stopped since 13:10 (the machine ran low on memory; restarted only on the owner's word). **Stage 3 done 2026-11-24** (`c27c1820bb..fa6b427b79`, committed straight onto `eck`): a hidden order key is not a tie, a baseline against regressions, a two-hour margin at date bucket boundaries, the browser run. **Verified on the merged tree 2026-12-01** (`2c65105736`): tests, fmt, clippy clean; store-call net, record replay, view twin, first boot as before; live twin 500 equal / 263 refused / 0 different, 24/24 frontend; baseline committed; the state replay 88/5 in `collectionHashes`, the reference's cache. **Acceptance round 2 (2026-12-01)**: glm-5.4 accepts, k3.1-pro and grok-4.7 hold - the drag sentence of stage 3 F was unmet and hidden by the browser tool (whose committed report had been edited by hand); the margin rested on a false premise: the reference buckets dates in Postgres with system tzdata **2026f**, not 2022a. **Stage 3b cut** (`eck/docs/wp/WP-070-group-by.md`): buckets from the reference's own zone data with golden data from its database, the drag moved to WP-072 by an explicit amendment, the baseline guard, `collectionHashes` by design, every run on the accepted build. **Stage 3b done 2026-12-02, merged `284ff37691`** (buckets from the reference's own tzdata 2026f, 1,934,000 golden buckets from its Postgres, 0 different; live twin 519 equal / 244 refused / 0 different, 24/24; every oracle as before, the state replay 93/0 with `collectionHashes` by design); rounds 3 and 4 fixed the browser exemption and the binding text (`7eab19c0af`). **ACCEPTED 2026-12-02** by the council (round 4: k3.1-pro and grok-4.7 ACCEPT; glm-5.4 ACCEPT in round 2). Follow-ups in `eck/collab/wp-070/state.md`, the last section. |
| WP-072 | A dragged card is stored: the stock `UpdateOneOpportunity` of a board's drag is refused by name today because its selection reaches `calendarEvent.title`, whose true values the import key was not shown for some records (WP-051's withheld fields); to be framed: serve the write when no withheld value is reached, or import those values with a caller who sees them, or learn the reference's visibility rule for calendar events | 070, 037, 051 | - | cut 2026-12-01 from WP-070 stage 3b (not framed) |
| WP-073 | Native record writes do what the reference does around the written record. The edit twin of WP-071 stage 2b-2b (2026-12-03: the same 80 edits on our engine and on a restore of the reference, both imported and compared) found that a native destroy keeps the `noteTarget` and `taskTarget` rows the reference deletes (3 + 3), does not null `person.companyId` when a company is destroyed (2), and keeps `timelineActivity` rows the reference deletes (6); a soft delete and a restore do not reach the targets (1 + 1 each); the timeline activities (44) and workflow runs (5) the reference makes for every write are not made; a standard view edited natively is written into its row where the reference stores an override. Every such difference is a later read that answers otherwise, where native writes are switched on. To be framed: the cascades of the reference (foreign keys, soft-delete rules) applied natively, or the write refused by name when the record is referenced by rows it would have to cascade; the Node-made side effects owned or refused | 037, 064, 071 | - | found 2026-12-03 (not framed); the numbers are in `eck/docs/notes/v2.65.1-state.md` on the sync branch (stage 2b-2b) |
| WP-071 | Adopting upstream `twenty/v2.65.1` (`eck/docs/wp/WP-071-upstream-v2.65.1.md`): 768 upstream commits after `twenty/v2.60.0`, the record API and the metadata modules rewritten in part. A second reference (`eck-crm-ref2651`, a clone of the v2.59.3 database upgraded by the v2.65.1 image; tunnel 3421) runs beside the old one, which keeps every recording valid. The tag merges into `eck-sync/v2.65.1` without a conflict and the fork guard passes against it (2026-12-01); fact file 06 re-derived for v2.65.1 (new: stored formula fields written by Node, a channel-visibility listener on `workspaceMember`, the inbox names of the AI-chat objects). Stage 0 measures the gap (the contract diff, the new frontend's requests, its first boot on our gateway, the importer and every oracle against the new reference); a panel frames the adoption from it | 070 | Sonnet workers | **stage 0 done 2026-12-02** (doc 16: records and identity import clean, the state import stops; the new frontend stops at `GetCurrentUser`); **framed 2026-12-02** by gpt-6.2-astra, qwen4-max, grok-4.7, gemini-4-hydrogen (`eck/collab/wp-071/state.md`): one release per engine, the sync branch short, a pinned reference pair, preserved served cases, the store migrated in place; **stage 1a done** (the release as data on `eck`, merged `06f32e5f51`: every oracle unchanged on v2.59.3); **stage 1b done** (doc 17 on the sync branch: on a pinned pair 144 of 3,357 reads differ, ten causes - the group-by `__typename`, three objects and two columns gone, `handle` added, `viewId` filtering, metadata lists; every caller is told 5 row-level rules on v2.65.1); **stage 2a done** (the sync branch on v2.65.1, merged `61ff7a1a32`: the v2.65.1 view rows, stored state format 3, a fresh base imported from the pinned v2.65.1 stack with 0 differences, the state replay 93 / 93 equal; view writes refused by name until stage 6; the release-neutral fixes it found taken onto `eck`, `94930f62c7`); **stage 2b-1 done** (doc 18 on the sync branch: the two stores of the pinned pair compared with the new `crm-storediff`, also on `eck`; existing rows keep their ids through the upgrade, only created rows get random ids; 23 parts of work, 11 classes the store cannot derive, among them the per-member roles every workspace with members gets); **stage 2b-2 framed again 2026-12-02** (round 2: gpt-6.2-sol, qwen4-max, grok-4.7): substitute the reference-owned part from the upgraded seed, carry the native part (records, view rows, identity), a gate on what the workspace wrote, copy-and-swap; **2b-2a done** (merged `e449742658`: the seed record, also on `eck`; `crm-migrate`, 30 refusals by name, copy-and-swap; the unedited pinned pair migrates to a store equal to the upgraded import in every part, the state replay on it 93 / 93 equal); **2b-2b done** (merged `42b03a8131`: 80 native edits made by our engine and by a restore of the reference, the restore upgraded by the v2.65.1 image, our store migrated: 0 findings against upstream's own upgrade; `$rev` 47,266 equal; sessions, keys, password hashes and the record journal carried; five refusals by name; stops at reading, building and activation leave the live store unchanged, a crash at activation not run; the completion marker; the comparer's id map and continuity checks, also on `eck`). **Resumed 2026-12-22 (the owner), on the server** (`~/eck-build` on 222.64: this laptop has neither the memory nor the disk for a build): the full run left over from 2b found 12 tests of `eck` that reopen a store after a fixed pause and fail on a slow disk, fixed with `crm_store::wait_until_closed`; `crm-migrate` had the same pause before its renames, which outside Windows succeed under a running engine, fixed on the sync branch. `eck` 2,004 passed / 0 failed / 5 ignored, the sync branch 1,988 / 0 / 58, clippy, fmt and fork guard clean on both; the deployment precondition is in `UPSTREAM_SYNC.md`. **Stage 3, first part done** (sync branch, `docs/notes/v2.65.1-state.md`): the exchange without a refresh token, the client configuration of v2.65.1, the new start-up operations owned (presence refused by name: the reference's answer depends on the caller), the new fields of `GetCurrentUser` but `canReadSomeRecords`, which waits for the caller permissions. **The owner moved the target to v2.74.0 on 2026-12-22** (published 2026-12-18; the amendment at the top of the package file): branch `eck-sync/v2.74.0`, the pinned pair `stack-2593p` / `stack-2740p`; the contract diff, the changed answers, the state import and the migration's hop are measured again there, then stage 3's remainder and stage 4. **Measured again on v2.74.0** (sync branch, `docs/notes/v2.74.0-state.md`): a fresh base imported (47,259 records, 4,092 state entities), the state replay 92 / 92 equal, the unedited store migrated v2.59.3 to v2.74.0 with 0 differences, `GetCurrentUser` equal for five callers but for what is ours by design. **Stage 4, caller permissions** (`docs/notes/v2.74.0-permissions.md`): the permission matrix recorded on v2.74.0 (5,876 files), the told and the enforced table derived from it, 5,558 cases with 0 different. Open: who may see which message and calendar event when channels are not shared with everybody; the migration with native edits on this hop; the record replay as each caller, the write twin, stages 5 to 7 |

### Phase 5 - search, files, live updates: the first release

Search through the brain; attachments and avatars; live updates filtered by
permission, fed by the event log. Not yet cut. Depends on work in the WMS
repository.

### The reach (ARCHITECTURE section 12) - small, and in parallel

| Id | Title | Depends on | Executor | Status |
|---|---|---|---|---|
| R1 | The decisive test: a minimal application on stock Twenty in production configuration | 003 | stronger worker | done 2026-11-18: `eck/docs/upstream/07`. Logic functions never run; a screen CAN reach an outside origin (anonymously, through CORS) - which overturned what the source reading had suggested |
| R2 | The thin shell: a warehouse panel on a company's record and a warehouse page, reading a stand-in for our engine live | R1 | Sonnet worker | done 2026-11-18 (`466f82ba8f`; `eck/wms-app/`, `eck/docs/upstream/09`). The panel is installed on the reference stack. Before anything is published: the demonstration data carries a real manufacturer's model names - replace them; look into the application token being answered on `workspaceMembers` and `messages` under a role that grants neither |
| R3 | Something to show: the engine with warehouse objects and search in it, or warehouse objects inside a stock Twenty | R1, phase 2 | - | not cut |
| R4 | The conversation with upstream: listing an application; remote objects | R3 | **the owner** | deferred by the owner on 2026-11-18 until R3 exists - "talk when something is ready" |

**What can start today:** in parallel WP-002, WP-006, WP-010 and WP-021, then
WP-005 and WP-020 - pure code with unit tests as their oracle.

Package numbers 011 to 017 and 022 to 028 of the earlier plans are retired:
with no Node in production, our service no longer reads Node's Postgres or
Redis at run time, and what remains of that is WP-044.

## Open branches

- `eck-review` (working copy `review`, sparse, only `eck/`): the standing copy the reviewers read; its `eck/collab/` is merged into `eck` after each round.
