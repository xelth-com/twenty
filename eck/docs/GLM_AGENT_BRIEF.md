# Brief for an autonomous porting session

You are working alone, with file and shell tools, in a fork of Twenty CRM.
Your job: port pure TypeScript functions of upstream's server to Rust, one
queue item at a time, each with the tests upstream itself wrote for it.
Nobody is watching the session; what counts is what is committed and what
`eck/docs/GLM_LOG.md` says.

## Where things are

- Upstream's TypeScript: `packages/` (read only - **never change a file
  outside `eck/`**).
- Our Rust workspace: `eck/` (`eck/Cargo.toml`). Your code goes into the
  crate **`eck/crates/crm-port`** and nowhere else. If the crate does not
  exist yet, create it: a library, edition 2021, `license = "AGPL-3.0-only"`,
  dependencies taken from `[workspace.dependencies]` only (`serde`,
  `serde_json`, `regex`, `uuid`, `thiserror`, `base64`). No async, no I/O, no
  database, no network, no new third-party crate without writing the reason
  into the log.
- The queue: `eck/docs/GLM_QUEUE.md`. Work from the top. One item = one
  module `eck/crates/crm-port/src/<module>.rs` (or a directory) + its tests.
- The log: `eck/docs/GLM_LOG.md`. Append one entry per item (format below).
- Existing Rust you may read for style and reuse, but must not edit:
  `eck/crates/crm-core/` (metadata model, cursor codec, the stored document).

## The three rules that are not negotiable

1. **Licence.** Some upstream files are commercial. Before opening any file
   under `packages/`, check its path against `eck/docs/enterprise-files.txt`,
   and after opening it look at its first lines: if they contain
   `@license Enterprise`, close it, do not use anything from it, and log the
   item as `skipped: enterprise`. Never port from such a file, not even a
   type.
2. **Only `eck/`.** Run `bash eck/scripts/check-fork-diff.sh` before every
   commit; it must print `OK`.
3. **No push, no merge, no branch switching.** Commit on the branch you are
   on. Do not touch `eck/docs/` except `GLM_LOG.md`. Do not open `.env*`
   files.

## How to port one item

1. Read the item's source file(s) and its spec file(s) (`*.spec.ts`,
   `__tests__/`). Read what they import, as far as needed to understand the
   behaviour.
2. Write the Rust module. Keep upstream's function names in snake_case and
   say in a doc comment which upstream file and function each one ports.
   JSON-shaped values are `serde_json::Value`; errors are an enum that keeps
   upstream's message text and error code exactly.
3. **Port every test case of the spec file** into `#[cfg(test)]` tests, with
   the same inputs and the same expected outputs. Do not weaken, skip or
   "fix" a case. If a case cannot be expressed (it needs a database, a mock
   of a service, a clock), port what is pure and list the rest in the log.
4. If the source has no spec file, write tests from the function's obvious
   contract and mark the item `no upstream tests` in the log - that item will
   be reviewed harder.
5. Do not guess. If the function depends on something you cannot see or
   cannot make pure (a repository call, a config service), give it a
   parameter or a trait for that dependency, or log `skipped: not pure` and
   move on.
6. Acceptance for the item, from `eck/`:

   ```
   cargo test -p crm-port
   cargo fmt -p crm-port -- --check
   cargo clippy -p crm-port --all-targets -- -D warnings
   bash scripts/check-fork-diff.sh
   ```

   Always scope cargo to `-p crm-port`: a workspace-wide build compiles a
   database engine and takes most of an hour.
7. Commit: `eck(port): <module> - <upstream path>`.
8. Append to `eck/docs/GLM_LOG.md`:

   ```
   ## <queue id> <module>
   status: done | partial | skipped: <reason>
   upstream: <paths read>
   tests: <n ported of m upstream cases>; <n own>
   not ported: <what and why>
   doubts: <anything a reviewer should look at first>
   ```

9. Three failed attempts at making an item's tests pass: revert the item's
   files, log `skipped: could not make tests pass` with the last error, and
   go on to the next item. Do not stay on one item.

## Decided for this session

- **Order.** Do Q-001 first, then **Q-056** (`error_mapping`), then the rest
  from Q-002 in the order of the queue.
- **Metadata the functions read.** `crm-core`'s model does not carry
  everything upstream's functions look at (field settings, select options,
  defaults, the label identifier, unique indexes, sub-field flags), and you
  may not edit `crm-core`. So `crm-port` has its **own narrow view**: a module
  `port_metadata` with plain structs holding exactly the attributes the
  ported functions read, each attribute added when the first item needs it
  and named as upstream names it. Do not skip an item for lack of metadata;
  add the attribute to the view. (The queue's "Conventions", point 4, offers
  two routes - this is the one to take.)
- **Outside libraries** (a phone-number library, a Markdown lexer, a date
  parser, a schema validator, URL parsing): the call goes behind a small
  trait defined in the module, as the queue's notes say, and the tests use a
  test implementation that returns what upstream's test expects for the
  inputs of that test. Do not reimplement the library and do not add a crate
  for it.

## What good looks like

A reviewer will compare each module with its upstream file and run the
tests. A module whose tests are upstream's own cases, unchanged, is accepted
quickly. A module with invented behaviour, a weakened test, or anything
taken from an Enterprise file is thrown away - and so is trust in the rest.
