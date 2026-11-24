# Handoff 15 - Fable: acceptance of WP-070 (group-by served natively: boards show their cards)

Date: 2026-11-24. Base commit: the tip of `eck-review` (= `eck`, `3d5e903e58`). The package is everything since the
framing: stage 1 (`d9509c322b`), 1b (`89fc009084`), 2a (`64ec8440b1`), 2b (`a800951ae2`), 2c (`3d5e903e58`);
range `d9509c322b^1..3d5e903e58`.

**Where you may read: only under `eck/`.** The upstream product's source (`packages/`) is not in this working copy on
purpose (parts of it are Enterprise-licensed); do not fetch anything outside `eck/` through git either.

## Question

Can WP-070 be accepted: is every group-by answer our engine gives equal to the reference's, is everything else refused
by name, and do the oracles prove it?

## What this is

A fork of Twenty CRM whose engine (Rust + SurrealDB `=4.0.1`, under `eck/`) serves Twenty's stock frontend with no
Node. Its law: serve or refuse - an answer equals what the reference server was recorded to answer, or the request is
refused by name (`eck_unsupported`); a wrong answer is the only failure. `<plural>GroupBy` is the record query behind
every board.

## Delta since the last review

Follows the core-contract checks (`handoffs/06`, replies 07-09; `handoffs/10`, replies 12 and 14) and
`eck/collab/wp-070/state.md`. The specification with every stage and decision: `eck/docs/wp/WP-070-group-by.md`. The
workers' accounts, stage by stage, with the test that failed before each rule: `eck/docs/notes/group-by.md`. What the
reference does, observed: `eck/docs/upstream/15-group-by-observed.md` (36 rules).

- Stage 2a: the core-contract leftovers; every dimension kind the stored form gives exactly; the order of groups; the
  other aggregates (`crm-core/src/group_by/{dimension,group_order,metrics}.rs`).
- Stage 2b: dates and time zones (`group_by/date.rs`, `crm-exec/src/zones.rs`; the reference's own zone list probed and
  derived into `compat/group-by-zones.json`; zones whose rules changed after the reference's tz release refused);
  several dimensions; records ranked by other keys.
- Stage 2c: the remaining validation sentences (from `compat/group-by-rules.json`, derived by
  `corpus/tools/derive-groupby-rules.mjs`), the recorded lenient selections, the `who` cases.

## CURRENT invariants claimed

1. One read of the object's table per request (a projection of what the answer needs); grouping, the cut, the ranking,
   the window and every aggregate in Rust from that result; relations of the nodes as for a list.
2. An undecided cut (groups or records) is refused by name.
3. Every reference sentence comes from a data file derived from the recordings; the order of checks is the recorded one
   (an order refusal before the permission check); answers that leak the reference's database or are its internal
   errors are refused by name, never copied.
4. Permissions are decided before the first store call; a request refused by permission or validation touches no table.
5. `sum` and `avg` only where exact; a dimension value only where the stored form gives the reference's raw value.
6. The twin cannot call a wrong answer equal (the strict oracle of stage 1b plus 2a's items 12-14).

## Evidence

- The live twin over the 763 cases of classes A-D, after stage 2c, on a store imported from the reference the day
  before: **519 equal, 0 different, 0 void, 0 drifted, 0 not run; the 24 frontend cases served and equal**; refused by
  name 244 (cut 106, aggregate 47, relation 37, view 18, dimension 8, value 7, date 4, records-order 2, selection 1, REST
  10, list filter refusals 3, parse 1). Stage 1 had 132 equal.
- Store-call net 4,663 cases, 2,665 equal, 0 wrong; the tests of `crm-core`, `crm-exec`, `crm-gateway`; fmt; clippy.
- A separate verification run on the merged tree after stage 1 (every test of eight crates, every oracle) gave every
  expected number; the stock board query answers five columns with ten cards each.
- **Not run since stage 1:** the browser (the demonstration has been stopped since 13:10 - the machine ran low on
  memory); a second full verification on the merged tree after 2c.

## Questions

- **Q1.** Is there a case in which the engine answers and the answer is not the reference's - by dimension kind, date
  bucket and zone, group order and cut, aggregate value and type, record order and window, cursor, validation sentence?
  Name the input.
- **Q2.** Invariant 3 and 4: a reference sentence written by hand, a check in the wrong order, a refused request that
  reads a table.
- **Q3.** Is the zone decision of stage 2b sound (the reference's list, the 2022a release, the refused zones)?
- **Q4.** Can the twin still hide a difference?
- **Q5.** What is missing before WP-070 can be called done for the stock frontend's boards?

Answer by number, findings with file and line, most severe first. A verdict: ACCEPT, ACCEPT WITH FOLLOW-UPS, or HOLD.
