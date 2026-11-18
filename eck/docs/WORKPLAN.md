# Work plan

The design is in `eck/docs/ARCHITECTURE.md`; read it before any work package.
This file says how work is cut, who does which part, and what is open.

The plan was re-cut on 2026-11-18 after the decision that records live in
SurrealDB (ARCHITECTURE D2). Phases 0 and 1 are unchanged; phase 2 is new.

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
- **Agentic** (a GLM session with file and shell tools): the worker does the
  apply-run-fix loop itself.

**Escalation.** If three rounds do not pass acceptance, the driver stops and
reports the last failure. The package then goes, unchanged and with that
report attached, to a stronger worker. If the stronger worker also fails, the
package is wrong - it hides a design decision - and returns to the
supervisor.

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
| WP-002 | Transparent reverse proxy | 001 | code worker | ready |
| WP-003 | Reference stack | - | driver | blocked: needs a host with a container runtime (ARCHITECTURE 14, question 1) |
| WP-004 | Contract snapshot script | 003 | driver | blocked on 003 |
| WP-005 | Request recorder | 002 | code worker | ready after 002 |
| WP-006 | Differential tester | 001 | code worker | ready |
| WP-007 | Record the first corpus | 003, 005 | driver | blocked on 003 |

Phase 0 is done when the stock frontend works through our service with
everything forwarded.

### Phase 1 - identity and metadata (stage A reads Node's Postgres)

| Id | Title | Depends on | Executor | Status |
|---|---|---|---|---|
| WP-010 | Metadata model and naming rules (no I/O) | 001 | code worker | ready (verified against upstream source 2026-11-18) |
| WP-011 | Metadata loader from Postgres | 010, 004 | code worker | drafting |
| WP-012 | Staleness watcher (Redis hash keys) | 011 | code worker | drafting |
| WP-013 | Caller identification: session cookie, ES256 bearer, keeping the session alive through Node | 001, 004 | stronger worker, supervisor review | drafting |
| WP-014 | Role and permission verdict | 011, 013 | stronger worker, supervisor review | drafting |
| WP-015 | Capability switches and the `eck_unsupported` error contract | 002 | code worker | drafting |
| WP-016 | The stage A boundary as data: `node-owned-objects.toml`, `record-derived-fields.toml`, their loader, and the gate on `/metadata` and `/mcp` | 015, 020 | stronger worker, supervisor review | drafting |
| WP-017 | Workspace members read from Node's Postgres (the one cross-store relation) | 010, 011 | code worker | drafting |

### Phase 2 - records on SurrealDB (standalone store)

| Id | Title | Depends on | Executor | Status |
|---|---|---|---|---|
| WP-020 | GraphQL operation classifier: serve, forward or refuse | 010 | code worker | ready after 010 (verified 2026-11-18; re-cut for three outcomes the same day) |
| WP-021 | Cursor codec | 001 | code worker | ready (verified 2026-11-18; vectors produced by running upstream's loop) |
| WP-030 | Storage interface, the standalone implementation, the `crm_record` table | 001 | stronger worker | drafting |
| WP-031 | Stored-document shape: a record to and from `data`, per field type | 010 | code worker | drafting |
| WP-032 | Filter compiler to SurrealQL, one package per operator family | 031 | code worker; executed tests | drafting |
| WP-033 | Ordering and keyset pagination to SurrealQL | 021, 032 | code worker; executed tests | drafting |
| WP-034 | Selection planner and result shaper | 031 | code worker | drafting |
| WP-035 | Write input: validation and normalisation per field type, position, actor | 031 | code worker | drafting |
| WP-036 | Executor: find one, find many | 014, 020, 030, 032-034 | stronger worker | drafting |
| WP-037 | Executor: create, update, delete, restore, destroy - one and many | 035, 036 | stronger worker | drafting |
| WP-038 | Relations: nested selections, one query per level; relations across the stage A boundary | 017, 036 | stronger worker | drafting |
| WP-039 | Aggregates and group-by | 036 | code worker; executed tests | drafting |
| WP-040 | Search | 036 | code worker; executed tests | drafting |
| WP-041 | Importer: a Twenty Postgres workspace into the record store; adopting the demo records Node inserts when a workspace is activated | 030, 031, 004 | code worker | drafting |
| WP-042 | First full comparison against the reference | 007, 036-041 | driver | drafting |

Package numbers 022 to 028 of the first plan are retired; their content is in
030 to 040.

About WP-021: with our own store the *content* of a cursor is ours and the
frontend treats it as opaque, so matching upstream byte for byte is no longer
required. The codec keeps upstream's format anyway - it is the natural one
and already specified - and the differential tester ignores cursor values by
rule.

The phase 2 specifications draw on `eck/docs/upstream/02-record-query-path.md`
and `05-...` for what the API must do, and on executed SurrealQL for how our
store does it. A package stays `drafting` until both are settled for it.

**What can start today, without the reference stack:** in parallel WP-002,
WP-006, WP-010 and WP-021, then WP-005 and WP-020. These are pure code with
unit tests as their oracle.

### Phase 3 - with the WMS

Fork side: an implementation of the storage interface that talks to the WMS;
the adapter definitions for WMS tables; the single sign-on hand-over. Not yet
cut into packages; each depends on work in the WMS repository (the storage
endpoint, synchronising `crm_record`, the sign-on assertion), which is
tracked there because it touches private code.

### Phase 4 - stage B

The metadata API and sign-in, natively. Not cut. Its order of work comes from
the recorded corpus: what the frontend actually asks of `/metadata`.

## Open branches

None.
