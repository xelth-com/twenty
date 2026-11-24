# Handoff 06 - Fable: core-contract check of WP-070 stage 1 (group-by for the boards)

Date: 2026-11-24. Base commit: the tip of `eck-review` (= `eck`). Stage 1 is the merge `d9509c322b`
(`d9509c322b^1..d9509c322b`: 18 files; Rust about +2,600 in `crm-core`, `crm-exec`, two lines in `crm-gateway`).

**Where you may read: only under `eck/`.** The upstream product's source (`packages/`) is not in this working copy on
purpose (parts of it are Enterprise-licensed); do not fetch anything outside `eck/` through git either.

## Question

Stage 2 will build every other rule of group-by (all dimension kinds, dates, two dimensions, the order of groups,
every aggregate, the validation answers) on what stage 1 made. **Is stage 1's structure safe to build on - and does it
keep the law "serve or refuse" (an answer equal to the reference's, or a refusal by name; a wrong answer is the only
failure)?** This is a check before more is built, not an acceptance.

## Delta since the last review

Follows the framing round (`handoffs/01-fable-framing.md`, replies 02 to 05, `state.md`): the specification
`eck/docs/wp/WP-070-group-by.md` was rewritten from your answers (thirteen decisions). Stage 1 built its item 1 of
"Stages". The worker's account: `eck/docs/notes/group-by.md`, "Stage 1".

| What | Where |
|---|---|
| The pure part: arguments to a plan or a refusal, grouping, the cut, `totalCount` and an exact `sum`, ranking by `position`, the rank window, the dimension value's form | `crm-core/src/group_by.rs`, `crm-core/src/group_by/tests.rs` |
| The executor: one read of the object's table, shaping by the list's functions, relations by the list's loader, the capacity refusals | `crm-exec/src/group_by.rs`, `crm-exec/src/lib.rs` (`prepare_root`, `run_root`) |
| Permissions: a group-by is `OpKind::Aggregate`; grouped, aggregated, node and (with edges) order fields are named fields | `crm-exec/src/access.rs` |
| The route | `crm-gateway/src/native.rs` (group-by joins `FindMany` / `FindOne`) |
| The refusals of the reference, word for word, from a data file derived from the recordings | `compat/group-by-rules.json`, `corpus/tools/derive-groupby-rules.mjs` |
| The proofs: a write between the one read and the relation reads, and between two requests; the store-call net with the corpus's group-by operations | `crm-exec/tests/group_by.rs`, `crm-exec/tests/store_calls.rs` |
| The comparator and the live twin (reads only) | `corpus/tools/groupby-compare.mjs` (+ `.test.mjs`), `groupby-twin.mjs`, `contract/v2.59.3/group-by/twin-cases.json` |

Served in stage 1, for every object: ONE dimension that is a SELECT field or a join column (`<name>Id`); the list's
`filter`; `limit` by rule 20; `totalCount` and `sum`; with `edges`, records ranked by `position` (then `id`), the
rank window of rule 21, the list's cursor. Everything else of group-by is refused as `group-by (<reason>)`.

## CURRENT invariants claimed

1. **One read.** A group-by request reads the object's table exactly once; grouping, the cut, the ranking and the
   window are made in Rust from that one result; relations of the nodes are loaded by the list's loader afterwards,
   as for a list.
2. **An undecided cut is refused by name**: more groups than the limit without an order that decides the boundary;
   records outside the window without an order that is total at the window's edges.
3. **The gate before the port**: only what a recording shows is served; every reference refusal comes from the data
   file; the order of the checks is the recorded one.
4. **Permissions are decided before the first store call**; a request refused by permission or validation touches no
   table (a capacity refusal follows a read the caller was allowed).
5. **`sum` is exact** (decimal accumulation, one conversion at the end) or refused by name where a stored value is not
   exactly representable.
6. **The twin cannot call a wrong answer equal**: a group is compared with its dimension values, `totalCount`, every
   selected aggregate and its records; a case whose data moved under the run is void; a credential failure is never
   compared.

## Evidence

- The worker's runs (2026-11-23, on its own build after a clean of every workspace crate): the live twin - all 24
  frontend cases served and equal; of the other 739 cases 108 equal and 631 refused by name (dimension 245, date 129,
  aggregate 87, relation 43, cut 30, group-order 27, dimensions 21, view 18, records-order 5, selection 4, and 22 that
  are not group-by reasons), 0 different, reference digests equal before and after; state replay 93 / 0 / 0 / 0;
  record replay 392 / 92 / 0; store-call net 4,663 / 2,658 / 0 wrong; the tests of `crm-core`, `crm-exec`,
  `crm-gateway`.
- **Not yet shown:** every test and oracle on the MERGED tree (it also holds four fix stages of another package in
  `crm-gateway`) - that run is in progress, by another worker, and its numbers are not in this brief.
- **A decision that did not hold as written:** "the cursor is the list's". In `records.probe.fSelect.null` the node
  does not select `position`, and the reference leaves `position` out of the cursor; stage 1 refuses that shape by
  name rather than build a rule from one recording.
- **A fault of the tool, found and fixed by the worker:** a first full twin run was void - the sessions expired after
  half an hour and both sides answered "Token has expired.", which compared as equal.

## Questions

- **Q1.** Invariant 1: is there any path on which the object's table is read a second time, or on which what is
  shown of a record comes from another moment than its group and count (the relation loader aside)?
- **Q2.** Invariant 2: a cut or a window that the code serves although the order does not decide it - ties at the
  boundary, `limit` coercions (0, negative, a float, absent), `offsetForRecords` -1 / 1.5 / beyond Int, a group whose
  size equals the window.
- **Q3.** Invariant 3: an input that reaches a guess - a dimension kind that is taken for a SELECT or a join column
  wrongly, a `groupBy` shape, a selection (unknown fields, `pageInfo` without `edges`, aggregates the object has no
  field for), two root fields, aliases, variables with defaults.
- **Q4.** Invariant 4: a request refused by permission that touches a table; a field that is used and not named in
  the `Access` (the grouped field, the summed field, `position`, the filter's fields, a relation of a node).
- **Q5.** Invariant 5: where can `sum` be wrong - null and absent values, an all-null group, negative and fractional
  numbers, `amountMicros`, the final conversion, a value of 2^53 and beyond?
- **Q6.** Invariant 6: a way for the comparator or the twin to count a wrong answer as equal or to hide a difference
  as "refused", "void" or "drifted".
- **Q7.** What in the structure (the module boundaries, the plan type, how refusals and reasons are produced, how the
  projection is built) must change BEFORE stage 2 adds dates, two dimensions, group order and the other aggregates -
  and what would you build first in stage 2?

Answer by number, findings with file and line, most severe first. A verdict: BUILD ON IT, BUILD ON IT AFTER FIXES
(which), or STOP.
