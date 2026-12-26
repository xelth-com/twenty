# eck/ - what this fork adds to Twenty

This repository is a fork of [Twenty](https://github.com/twentyhq/twenty).
Everything outside this directory is upstream's, unmodified, at the release
named in `UPSTREAM_VERSION`. Everything inside it is ours.

**What we are building:** a warehouse-management engine for Twenty.

- *The engine:* Twenty's frontend, as shipped, on our own backend - Rust and
  SurrealDB, nothing else in production. Records, sign-in and definitions
  are ours; an AI retrieval layer works on the same database. Standalone, the
  service has its own embedded database; next to our warehouse system it
  stores the records in that system's database, where they synchronise
  between nodes.
- *The reach:* a way for a stock Twenty installation, on upstream's own
  server, to use our warehouse - an application in Twenty's format, and a
  proposal for remote objects upstream.

**State (2026-12-25):** follows Twenty v2.74.0, not ready for production. The service
signs users in, answers the frontend's start, reads and writes records (filters,
order, cursor pages, group-by, relations) with the permissions of the caller's
role, serves saved views and the navigation menu, searches, and answers reads
over `/rest`; each of these is compared with the stock server (`stack/`). Of the
500 operations the stock frontend can send, 78 are served in full or in part, 105
are refused under a decision and 317 are still to do: changes of the data model,
settings and identity, uploads, dashboards, workflows, mail and more. The list is
`docs/notes/surface.md`. What is not served is refused by name, never guessed.

## Where to start

| You want to | Read |
|---|---|
| understand the design and why | `docs/ARCHITECTURE.md` |
| pick up work | the plan, `.c3/ROADMAP.md` (kept locally, not in this repository), then the package under `docs/wp/` |
| update to a new upstream release | `docs/UPSTREAM_SYNC.md` |
| know how upstream actually behaves | `docs/upstream/` - facts with file and line references, per release |

## Layout

```
UPSTREAM_VERSION         the upstream release this branch is based on
fork-allowlist.txt       upstream paths we are allowed to change (empty)
scripts/                 check-fork-diff.sh and, later, contract and stack scripts
docs/                    architecture, work plan, work packages, upstream facts
crates/                  the Rust workspace (from WP-001)
patches/                 what we change in the database engine (applied by scripts/engine.sh)
stack/                   the reference stack (from WP-003)
contract/, corpus/, compat/   generated and recorded test material
wms-app/, ts-modules/    later phases
```

## Building

```bash
bash eck/scripts/engine.sh       # once, and again when a file under patches/ changes
cd eck && cargo build --workspace
```

`engine.sh` fetches the published `surrealdb-core`, checks its checksum and applies our patch to it (`patches/`). As published it now and then
loses rows of a large read without an error: `docs/notes/surrealdb-4.0.1.md`, "Short reads". What to type for tests and single crates, and what to do
when a dependency changes: `docs/notes/build.md`.

## Rules

1. **Change nothing outside `eck/`.** `scripts/check-fork-diff.sh` checks it.
2. **Do not read files marked `/* @license Enterprise */` as a reference**
   for code here.
3. **A request that touches records is answered by us or refused with an
   explicit error - never forwarded.** In development mode a Twenty server
   stands behind our service; it has the same record API over empty tables
   and would answer, wrongly, with nothing.

## Licence

Everything under `eck/` is AGPL-3.0-only, the licence of the upstream code it
derives from. Upstream's own licence terms, including the commercial terms
for its Enterprise-marked files, are in the repository's root `LICENSE`.
