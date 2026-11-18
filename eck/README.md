# eck/ - what this fork adds to Twenty

This repository is a fork of [Twenty](https://github.com/twentyhq/twenty).
Everything outside this directory is upstream's, unmodified, at the release
named in `UPSTREAM_VERSION`. Everything inside it is ours.

**What we are building:** a Rust gateway that sits in front of the unmodified
Twenty server. It forwards every request by default and answers the heavy,
stable ones - record queries - natively against the same Postgres database.
When our code is behind an upstream release, the gateway forwards and
upstream's code does the work. Upstream's frontend is used as shipped.

**State (2026-11-18):** design and work plan written; the Rust workspace
exists as an empty skeleton (WP-001). No behaviour yet - `docs/WORKPLAN.md`
has the current status of every package.

## Where to start

| You want to | Read |
|---|---|
| understand the design and why | `docs/ARCHITECTURE.md` |
| pick up work | `docs/WORKPLAN.md`, then the package under `docs/wp/` |
| update to a new upstream release | `docs/UPSTREAM_SYNC.md` |
| know how upstream actually behaves | `docs/upstream/` - facts with file and line references, per release |

## Layout

```
UPSTREAM_VERSION         the upstream release this branch is based on
fork-allowlist.txt       upstream paths we are allowed to change (empty)
scripts/                 check-fork-diff.sh and, later, contract and stack scripts
docs/                    architecture, work plan, work packages, upstream facts
crates/                  the Rust workspace (from WP-001)
stack/                   the reference stack (from WP-003)
contract/, corpus/, compat/   generated and recorded test material
wms-app/, ts-modules/    later phases
```

## Rules

1. **Change nothing outside `eck/`.** `scripts/check-fork-diff.sh` checks it.
2. **Do not read files marked `/* @license Enterprise */` as a reference**
   for code here.
3. **When unsure what the Node server would do, forward the request.**

## Licence

Everything under `eck/` is AGPL-3.0-only, the licence of the upstream code it
derives from. Upstream's own licence terms, including the commercial terms
for its Enterprise-marked files, are in the repository's root `LICENSE`.
