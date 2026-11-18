# Work plan

The design is in `eck/docs/ARCHITECTURE.md`; read it before any work package.
This file says how work is cut, who does which part, and what is open.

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
  the differential tester for anything that must match Node.

## Who does what

| Role | Does | Does not |
|---|---|---|
| **Supervisor** (the flagship session) | Architecture; writing and sizing packages; reviewing `crm-auth` and the precondition logic; promoting a capability in `eck/compat/capabilities.toml`; anything touching licensing | Write module code that a package could specify |
| **Driver** (a tool-using worker session) | Takes one package: gets the code written, applies it, runs the acceptance command, feeds failures back, reports | Change a package's specification, the architecture, or a capability's mode |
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
package is marked for one, and for two jobs GLM is never given: checking a
specification against upstream source before it is handed out, and anything
in `crm-auth` or the precondition logic.

**A specification is verified before it is implemented.** The code worker's
tests come from the package text, so a wrong rule in the text yields wrong
code that passes. Before a package derived from upstream behaviour becomes
`ready`, a stronger worker that did not write it checks each rule against
upstream source, and each literal test vector is produced by running
upstream's own code or library, not by reasoning about it.

**Rules that hold for every package**

1. Create and change files only under `eck/`. Run
   `eck/scripts/check-fork-diff.sh` before reporting.
2. Never open a file marked `/* @license Enterprise */` as a reference. If
   the behaviour you need is only there, report that and stop.
3. "I do not know what Node does here" is answered by returning `Unsupported`
   (ARCHITECTURE D4), never by a guess.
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
| WP-003 | Reference stack | - | driver | blocked: needs a host with a container runtime (ARCHITECTURE 12, question 1) |
| WP-004 | Contract snapshot script | 003 | driver | blocked on 003 |
| WP-005 | Request recorder | 002 | code worker | ready after 002 |
| WP-006 | Differential tester | 001 | code worker | ready |
| WP-007 | Record the first corpus | 003, 005 | driver | blocked on 003 |

Phase 0 is done when the stock frontend works through the gateway and
replaying the corpus through the gateway and directly gives zero differences.

### Phase 1 - identity and metadata

| Id | Title | Depends on | Executor | Status |
|---|---|---|---|---|
| WP-010 | Metadata model and naming rules (no I/O) | 001 | code worker | ready (verified against upstream source 2026-11-18) |
| WP-011 | Metadata loader from Postgres | 010, 004 | code worker | drafting |
| WP-012 | Staleness watcher (Redis hash keys) | 011 | code worker | drafting |
| WP-013 | Caller identification: session cookie, ES256 bearer | 001, 004 | stronger worker, supervisor review | drafting |
| WP-014 | Role and permission resolution, precondition verdict | 011, 013 | stronger worker, supervisor review | drafting |
| WP-015 | Capability manifest and upstream-version gate | 002 | code worker | drafting |

### Phase 2 - native reads

| Id | Title | Depends on | Executor | Status |
|---|---|---|---|---|
| WP-020 | GraphQL operation classifier | 010 | code worker | ready after 010 (verified 2026-11-18) |
| WP-021 | Cursor codec | 001 | code worker | ready (verified 2026-11-18; vectors produced by running upstream's loop) |
| WP-022 | Filter compiler | 010 | code worker, several packages by operator family | drafting |
| WP-023 | Ordering and pagination planner | 021, 022 | code worker | drafting |
| WP-024 | Selection planner and result shaper: scalar and composite fields | 010 | code worker | drafting |
| WP-025 | Executor: find one / find many end to end, shadow mode | 011, 014, 020-024 | stronger worker | drafting |
| WP-026 | Relations (nested selections) | 025 | stronger worker | drafting |
| WP-027 | Aggregates and group-by | 025 | code worker | drafting |
| WP-028 | Search | 025 | code worker | drafting |

The phase 2 specifications are derived from
`eck/docs/upstream/02-record-query-path.md`. A package stays `drafting` until
that file answers every question its specification raises.

**What can start today, without the reference stack:** in parallel WP-002,
WP-006, WP-010 and WP-021, then WP-005 and WP-020. These are pure code with
unit tests as their oracle. Everything that must be compared
with Node waits for WP-003.

### Phase 3 and later

Listed in ARCHITECTURE section 10; not yet cut into packages. WASM (section 9
A) starts with one spike package, cut when phase 2 is under way.

### Work in the WMS repository

Single sign-on, the outbound change feed, verifying the existing Twenty
connector against a live server and the licence scope are WMS-side work. They
are tracked in the WMS repository, not here, because they touch private code.

## Open branches

None.
