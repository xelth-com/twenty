# Handoff 01 - Fable: framing of WP-070 (group-by served natively)

Date: 2026-11-22. Base commit: the tip of branch `eck-review` (= `eck`). Nothing of this package is built.

**Where you may read: only under `eck/`.** This working copy is sparse on purpose: the upstream product's source
(`packages/`) is not in it, because parts of it are Enterprise-licensed and this engine is written without ever
opening them. Do not fetch anything outside `eck/` through git either.

## What this is

A fork of Twenty CRM whose engine (Rust + SurrealDB `=4.0.1`, under `eck/`) serves Twenty's stock frontend with no
Node, Postgres or Redis. Its law: **serve or refuse** - an answer equals what the reference server was recorded to
answer, or the request is refused by name (`eck_unsupported`); a wrong answer is the only failure. Lists, single
records, list aggregates, record writes, permissions and view editing are native. The record query behind every
board, `<plural>GroupBy`, is refused by name today: a board shows its columns and no cards.

## The ask

Frame the package before any code: read the draft specification and say where its decisions are wrong, risky or
missing an option I did not list.

- The draft: `eck/docs/wp/WP-070-group-by.md` (twelve proposed decisions, three stages, six questions).
- What the reference does, observed (reads only, 790 recordings): `eck/docs/upstream/15-group-by-observed.md` -
  section 7 is the 36 rules, section 9 what is open, section 10 what surprised the observer.
- The engine it must fit: `eck/crates/crm-exec/src/lib.rs` (the executor: `prepare_find_many`, `run_find_many`,
  `load_around`), `eck/crates/crm-core/src/{filter,order,select,aggregate,cursor}.rs`, `eck/crates/crm-exec/src/access.rs`
  with `eck/crates/crm-perm/src/enforce.rs` (permissions), `eck/crates/crm-store/src/lib.rs` (the one reading call),
  `eck/crates/crm-exec/tests/store_calls.rs` (the net every store call must pass), and the ported, so far unused
  upstream logic in `eck/crates/crm-port/src/{group_by_args,graphql_format_result,tail_zoned}.rs`.

## Constraints that are not open

- Serve or refuse; a data file is derived from recordings, never written by hand.
- One table per object; the store's single reading call takes SurrealQL text and bindings; every statement has a limit.
- The permission decision is taken before the first store call; a refused request touches no table.
- No `unsafe`; no `unwrap` / `expect` / indexing on outside data.

## Questions

Q1 to Q6 at the end of the draft. Answer by number. For each decision you would change, say what you would do
instead and what evidence in the recordings or the code makes you say so. Name first the one thing most likely to
produce a wrong answer in production if the draft is built as written.
