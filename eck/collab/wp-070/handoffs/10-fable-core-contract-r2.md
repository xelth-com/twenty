# Handoff 10 - Fable: core-contract check of WP-070, round 2 - stage 1b, your findings

Date: 2026-11-24. Base commit: the tip of `eck-review` (= `eck`; `89fc009084` is the merge of stage 1b).

**Where you may read: only under `eck/`.** The upstream product's source (`packages/`) is not in this working copy on
purpose (parts of it are Enterprise-licensed); do not fetch anything outside `eck/` through git either.

## Question

Round 1 of this check (brief `handoffs/06`, replies 07 to 09) said "build on it after fixes". Stage 1b was built from
those findings. **Is each finding resolved, did stage 1b introduce a defect, and may stage 2 (every other rule of
group-by) now be built on this?**

## Delta since the last review

Follows: `handoffs/07-codex-core-contract-openai.md` (F07-1..11), `08-kimi-core-contract-kimi.md` (F08-1..4),
`09-grok-core-contract-grok.md` (F09-1..7), and the decisions in `eck/collab/wp-070/state.md` ("Core-contract check of
stage 1"). The specification: `eck/docs/wp/WP-070-group-by.md`, "Stage 1b" (items 1 to 11). The worker's account with
the test that failed before each fix: `eck/docs/notes/group-by.md`, "Stage 1b". The diff: `89fc009084^1..89fc009084`
(16 files).

| Items | Findings | What changed | Where |
|---|---|---|---|
| 1 | F07-3, F08-2, F09-1 | The twin exits non-zero when a frontend case is not served and equal; a credential failure in any form is never compared and is counted apart | `corpus/tools/groupby-twin.mjs`, `groupby-verdict.mjs` |
| 2 | F07-4, F08-1, F09-3 | Every root of `data` is compared; the key sets must be equal | `corpus/tools/groupby-compare.mjs` |
| 3 | F07-7 | A refusal counts only in its full envelope: GraphQL - HTTP 200, one error, `eck_unsupported`, a non-empty reason, `data` null; **REST (a decision of the supervisor's, see below)** - HTTP 404 with exactly the body `native::refusal` makes | `groupby-compare.mjs` |
| 4, 5 | F07-1, F07-8 | Ties keep the order outside the tied run; a page's cursors must be its first and last edges' | `groupby-compare.mjs` |
| 6 | F07-2, F08-4, F09-4 | The digest covers every column of every object a case reads (from the recorded schema), soft-deleted rows included; a failed or incomplete digest voids the run; a case that differs and whose data moved stays in "different". Class A cases digest nothing (error answers read no rows). A file's signed `url` is left out (the reference signs a new one on every read) | `groupby-twin.mjs` |
| 7 | - | Comparator and twin tests (the twin test runs the real twin against stub servers): 36 of 36; before the fixes the new ones failed | `groupby-compare.test.mjs`, `groupby-twin.test.mjs` |
| 8 | F07-5, F09-2 | A join-column group whose target changed between the one read and the relation reads: the executor asks once more from the start; a second contradiction is refused as `group-by (consistency)` | `crm-exec/src/group_by.rs`; tests with a store that queues a write after the next read of a table |
| 9 | F07-9, F08-3 | The one read is a projection of the keys the answer needs; `Options.group_by_bytes_max` is checked as rows are taken | `crm-exec/src/group_by.rs`, `lib.rs` |
| 10 | F07-6, F09-6 | `sum` served only for integers with absolute value below 2^53, and a sum of absolute values below 2^53; otherwise `group-by (aggregate)` | `crm-core/src/group_by.rs` |
| 11 | F07-10, F07-11 | A join column is a dimension only for an active, ordinary many-to-one relation, and only when the caller may read the target object (asked before the first store call; no audit-only `pointed_at` entry any more) | `crm-core/src/group_by.rs`, `crm-exec/src/access.rs` |

Not changed, by decision: relations of nodes (also of the same object) load as for a list (F09-5); an unknown field in a
node or `pageInfo` stays refused (F09-7) until stage 2.

**The REST decision.** Under item 3 nine class A REST cases first came out "different": the gateway refuses a REST path
with HTTP 404 (`crm-gateway/src/proxy.rs`, `no_upstream`: a non-GraphQL path gets 404 and the same `native::refusal`
body). That is the gateway's deliberate refusal shape for a non-GraphQL path, not a wrong answer; the oracle accepts it
strictly (status, body, nothing more), for REST cases only, with tests of ten wrong forms.

## Evidence

- The worker's final runs, on its own build after a clean of every workspace crate: the tests of `crm-core` (lib 180,
  fixtures 3), `crm-exec` (lib 2, exec 46, group_by 11, phone_golden 2, write 30, store_calls 1), `crm-gateway` (lib 67
  and ten integration targets); fmt; clippy `-D warnings`; store-call net 4,663 / 2,658 / 0 wrong; the live twin over
  763 cases: the 24 frontend cases served and equal, 0 different (after the REST decision), A 19 equal / 99 refused,
  B 28 / 177, C 75 / 305, D 10 / 50; no credential failure, no case not run, no drift; item 11 refused none of the 24.
- The supervisor: merged, built from the main checkout after a clean, the demonstration restarted; the stock board
  query `OpportunitiesGroupByRecords` answers five columns with ten cards each.
- **Not run:** the full 763-case twin after the REST decision (only the REST cases were run again: 11 cases, exit 0);
  the browser.

## Questions

- **Q1.** For each finding of yours in round 1: resolved, partly, or not - with file and line where it is not.
- **Q2.** Did stage 1b introduce a defect - in the retry of item 8 (a loop, a second read of the object's table in one
  attempt, an answer from the first attempt leaking), the projection (a field the node plan reads that the projection
  leaves out), the permission probe of item 11 (a request refused by permission that now touches a table), the
  comparator (a wrong answer now accepted)?
- **Q3.** Is the REST decision right, or does it let something through?
- **Q4.** May stage 2 be built on this? What should stage 2 build first?

Answer by number, findings with file and line, most severe first. A verdict: BUILD ON IT, BUILD ON IT AFTER FIXES
(which), or STOP.
