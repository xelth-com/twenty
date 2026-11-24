# Handoff 08 - Kimi (kimi): core-contract-kimi

Date: 2026-11-24 09:41 local. Author: Kimi (kimi) (model kimi-code/k3.1-pro, effort tier in the model id), kimi-cli (version unknown).
Reviewer: kimi :: kimi-code/k3.1-pro [kimi] (provider from roster, model from roster; engine kimi (C:\Users\Dmytro\.kimi-code\bin\kimi.exe); provider fingerprint 282da20c8e15; harness kimi-cli (version unknown)).
Preflight: ok: signed in (usable reply 19 min ago).
Effort: nothing sent (requested xhigh, mapping model-tier, by caps-v1: engine kimi, the tier is part of the model id; not confirmed by the provider). Consultation id: 08771a76-16b0-4188-86e0-f2e38d2f6be9.
Invocation: `codex-consult.ps1` (mode: new, sandbox: read-only, purpose: core-contract). Argv: `kimi -p Your brief is the file C:\Users\Dmytro\AppData\Local\Temp\codex-consult-prompt-b3cbb5dc2a2344879336d8a3418d9d64.txt. Read it completely first, then follow it; answer in the format it requires. --output-format stream-json -m kimi-code/k3.1-pro` (a pointer to the prompt file, inline in argv: --prompt).
Isolation: the reviewer ran in a throwaway git worktree `C:\Users\Dmytro\AppData\Local\Temp\c3-kimi-wt-f01ed63373b749afa92c12e73e2deed1` of HEAD a8d985f49a9b (removed after the run).
Parent thread: (none - new thread). Result thread: `session_b5a18620-b5b8-4da5-95fe-707d325e14f5` (source: events).
Brief: `eck/collab/wp-070/handoffs/06-fable-core-contract.md` (sha256 f3b9e0c3fba3). Reviewed: a8d985f49a, base a8d985f49a9bb6109d9cd3ca56b3fcb8055ea0bd, tree sha256 8b8135a57083, 0 changed files.
Bridge outcome: usable reply. Wall time: 686.5 s. Tokens: not reported by kimi.
Engine turns: 1.
Warnings: routing: no lab known for #16 grok :: grok-4.7 [grok] (its model id has no known vendor prefix) - it counts as a lab of its own; give its roster entry a "lab".
Timeout: 2400 s (the default of purpose core-contract); continuation after a timeout kill: up to 900 s.
Verdict: ADVISE - BUILD ON IT AFTER FIXES: the single-root engine slice is conservative, but the multi-root comparator, twin success gate, projection budget, and drift digest must be corrected before stage 2 relies on them. Findings: 2 blocker, 2 major, 0 minor, 0 note (F08-1..F08-4, tracked in `findings.json`). Structured reply (prompt-only transport): `handoffs/08-kimi-core-contract-kimi.reply.json`.
Raw event stream: `handoffs/08-kimi-core-contract-kimi.events.jsonl`.
Verbatim reply follows.

---

**Verdict: BUILD ON IT AFTER FIXES.** I found no wrong-answer path in the accepted single-root SELECT/join-column slice. Fix findings #1 and #2 before trusting any stage-2 oracle; make the projection and dependency-digest changes in #3 and #4 as part of the structural groundwork.

## Q1 — one read and snapshot

For one group-by root, the object table is read once at `eck/crates/crm-exec/src/group_by.rs:161`; grouping, sums, ranking and windows consume those owned `Data` rows (`:199-227`), and node shaping receives the same rows (`:246-251`). Only node relations are loaded later (`:229-235`). A join-column target check reads the target table, not the object table (`:200-205`, `:263-303`); self-relations are refused at `eck/crates/crm-core/src/group_by.rs:479-483`. Distinct roots execute sequentially and independently (`eck/crates/crm-exec/src/lib.rs:345-402`), so “once” is per root, not per multi-root HTTP request. Apart from the explicitly inherited relation behavior, I found no split snapshot.

## Q2 — cuts, coercion and windows

No served undecided cut was found. More groups than `limit` without group ordering are refused (`group_by.rs:834-843`). Record windows use clamped ranks and check both internal boundaries against client keys only (`:1007-1038`); an empty out-of-range window needs no order, and exactly ten records have no cut. Limit defaults and positive-integer handling are explicit (`:506-535`); offsets implement null/zero, `-1`, positive truncation and huge-empty behavior (`:538-573`). Tests cover the requested values, both tied edges, and the exact-window case (`group_by/tests.rs:243-267`, `:394-457`).

## Q3 — gate and selection

The gate accepts only active SELECT `true` and valid many-to-one join columns; other types, dates, relations, unnest and malformed shapes become named refusals (`group_by.rs:378-503`). Singleton objects, root aliases, variable defaults and absent variables follow the shared argument path (`eck/crates/crm-core/src/args.rs:12-79`). Unknown group-root aggregates become null through `plan_connection` (`eck/crates/crm-core/src/select.rs:467-487`). Unknown edge/node/pageInfo fields are instead refused (`:425-440`, `:458-462`, `:589-592`), which is safe for stage 1 although stage 2 must implement the recorded null behavior. PageInfo-only groups receive no rows and therefore null cursors (`group_by.rs:1052-1057`). Distinct multiple roots are served, but finding #1 makes their current oracle invalid.

## Q4 — permissions

All plans and accesses are built before execution; validation answers bypass permission and all permission decisions precede the first root read (`crm-exec/src/lib.rs:357-378`). `group_access` names dimension, sums, nodes, client order keys and relations, filters the id tie-break and filter fields, and includes the join target (`crm-exec/src/access.rs:300-344`). I found no omitted used field. The store-net run remains unverified here and its new group-by corpus coverage is Admin-only (`crm-exec/tests/store_calls.rs:229-255`).

## Q5 — sum

Null and absent values are skipped, all-null gives null, signed whole values accumulate in `i128`, and inputs or intermediate totals beyond 2^53 are refused (`group_by.rs:853-925`). The sole final integer conversion is exact within that bound. Fractions are refused. Cancellation can also be refused when an intermediate exceeds 2^53 despite an exact final result; that is over-refusal, not wrong output. Replace this with the general exact-decimal accumulator before `avg` and fractional sums.

## Q6 — comparator and twin

Single-root comparison includes dimensions, counts, aggregates, edges and page state. However, finding #1 is a concrete false-equal path, finding #2 permits successful runs with required cases refused or skipped, and finding #4 leaves movement outside the declared dependency guard.

## Q7 — stage-2 structure

Before adding rules, change `dimension`/`Group.value` to ordered vectors, replace `SumOf`/`GroupItem::Sum` with a general aggregate plan and exact accumulator, and add a group-order representation referencing dimension indexes or computed aggregates rather than stored-row `Term`s. Keep reference sentences data-derived and validation precedence explicit. Implement finding #3’s explicit projection at the same time. The first functional rule I would add is group ordering with boundary-tie tests, followed by text record ordering for the stock board.

Not read: unrelated executor/store internals and every individual recording. No diff or test command was permitted; merged-tree results remain worker-reported.

## Requested checks

- **RC1:** From repository root, run `cargo test -p crm-core -p crm-exec -p crm-gateway && node --test eck/corpus/tools/groupby-compare.test.mjs` (workspace-write; merged tree; all tests must pass; 30 minutes).
- **RC2:** Add and run negative controls for findings #1–#2: alter only a second root and require `different`; make one frontend replay refuse and omit a key credential, requiring nonzero exit both times (workspace-write; 15 minutes).
- **RC3:** Run the full live twin on the merged tree with fresh store and both key configurations (read-only record data, workspace-write local artifacts); require 24/24 frontend equal, zero `not run`, zero different and matching digests (45 minutes).
- **RC4:** For finding #3, execute one matching row with a huge unselected field under an instrumented store; observe whether the full document is materialized before refusal, then repeat after explicit projection (workspace-write; 15 minutes).

---

### Findings

- **F08-1** [blocker] `eck/corpus/tools/groupby-compare.mjs:218`, `eck/corpus/tools/groupby-compare.mjs:237`, `eck/corpus/tools/groupby-compare.mjs:336` - A successful multi-root response whose first root is an array is classified and compared only through its first data value; a wrong later group-by root can be reported equal. Trigger: A request has two distinct group-by roots and the second root differs while the first root and response keys match. Evidence: read-code: rootValue selects Object.values(data)[0], classify reads roots[0], and compare subsequently compares only eg and ag derived from that first value. Verify: Add a comparator test with two array-valued roots, change only the second root, and require outcome different. Remedy: Classify and compare every root by response key with its own arguments and ordering class; until then, refuse multi-root group-by comparisons rather than reporting equality.
- **F08-2** [blocker] `eck/corpus/tools/groupby-twin.mjs:227`, `eck/corpus/tools/groupby-twin.mjs:263`, `eck/corpus/tools/groupby-twin.mjs:271`, `eck/docs/wp/WP-070-group-by.md:133` - The twin can exit zero when mandatory frontend cases are refused or not run, so a successful process does not enforce the specification's must-serve requirement. Trigger: The engine returns eck_unsupported for a frontend replay, or a key-caller case has no ours key and ask returns null. Evidence: read-code: Missing credentials and authentication failures become not run; frontend refused is reported but not run is omitted from that summary; exit status depends only on different and moved. Verify: Run one frontend negative control that refuses and another with a required credential absent; both runs must exit nonzero. Remedy: Fail on every not-run case and, whenever frontend cases are selected, require exactly the expected 24 cases with every outcome equal; include not-run in the frontend report. Supersedes: F02-13, F03-5.
- **F08-3** [major] `eck/crates/crm-exec/src/group_by.rs:168`, `eck/crates/crm-exec/src/group_by.rs:182`, `eck/docs/wp/WP-070-group-by.md:48` - The implementation reads whole stored documents rather than the specified field projection, and its 64 MiB check occurs only after the store has returned all rows, so the stated byte budget does not bound read materialization. Trigger: Matching rows contain large unselected values, or one required value exceeds the byte budget. Evidence: read-code: The statement is SELECT data; rows_of and data_of materialize every document before serialized bytes are accumulated and checked. Verify: Use an instrumented store and a row with a large unselected field to observe the full result allocation before the capacity refusal. Remedy: Project only planned keys in SQL and enforce a response-byte limit at the store/read boundary or through chunked reading if the budget is intended to bound peak memory. Supersedes: F02-4.
- **F08-4** [major] `eck/corpus/tools/groupby-twin.mjs:181`, `eck/corpus/tools/groupby-twin.mjs:186`, `eck/corpus/tools/groupby-twin.mjs:248`, `eck/docs/wp/WP-070-group-by.md:128` - The twin's movement guard is not the specified digest of ids and values read: it hashes only id, updatedAt and deletedAt and hardcodes three relation object types. Trigger: A relevant value changes without updatedAt, or a selected relation belongs to an object outside companies, people and workspaceMembers. Evidence: read-code: digestOf selects only three fields; RELATION_OBJECTS is fixed; only movement of the root or those three relations voids a case. Verify: Exercise digest construction with a value-only change and with a fourth relation type; both must invalidate the affected case. Remedy: Derive relation dependencies from each document and digest every value needed by the answer, failing closed on digest fallback or incomplete pagination. Supersedes: F02-9, F03-8.

### Prior findings

- F02-1 - fixed - Object grouping, counts, nodes and cursors now share one read; later relation reads are explicitly inherited list behavior.
- F02-2 - fixed - Undecided group cuts and record-window boundaries are refused.
- F02-3 - fixed - The specification now distinguishes post-read capacity refusal from pre-read validation and permission refusal.
- F02-4 - still-open - Row and byte checks exist, but finding #3 supersedes this with the whole-document materialization gap.
- F02-5 - fixed - Offsets are implemented as a Rust rank window, including -1, 1.5 and beyond Int.
- F02-6 - fixed - PageInfo without edges has no page rows and null cursors.
- F02-7 - fixed - A recording-keyed gate and data-derived refusals constrain the accepted shapes; other inputs are named refusals.
- F02-8 - fixed - Group-by is Aggregate with or without edges, and record order fields are named only with edges.
- F02-9 - still-open - Live comparison replaces totals, but finding #4 shows the dependency digest remains incomplete.
- F02-10 - still-open - Variable-aware classification is fixed; stock text record sorting remains deferred to stage 2.
- F02-11 - fixed - Calendar acceptance was explicitly removed from the claim pending a recorded document.
- F02-12 - fixed - Stage 3 now explicitly requires the second session to ask again.
- F02-13 - still-open - Class counts are corrected, but finding #2 shows required frontend refusals and skips still do not fail the tool.
- F03-1 - fixed - The object's nodes and aggregates now come from one read.
- F03-2 - fixed - Affected dimensions and aggregates remain refused where empty-versus-null cannot be represented.
- F03-3 - fixed - Stage 1 specifies and implements exact integer accumulation with one final conversion; fractional and general aggregate work remains stage 2.
- F03-4 - fixed - Per-group id-binding reads were removed.
- F03-5 - still-open - The class/count contradiction is fixed; the must-serve enforcement hole is replaced by finding #2.
- F03-6 - fixed - Explicit unnest is refused.
- F03-7 - fixed - All dates are refused in stage 1; exact zone validation is specified before stage-2 bucketing.
- F03-8 - still-open - Finding #4 replaces the totals concern with concrete omissions in the new digest.
- F03-9 - fixed - Calendar is no longer claimed.
- F04-1 - fixed - Frontend comparisons now use class-appropriate group-set semantics and exact record order where classified.
- F04-2 - fixed - Whole-group comparison includes aggregates and counts; accepted stage-1 sums use exact integer accumulation.
- F04-3 - fixed - The second object-table read and id-based rehydration were removed.
- F04-4 - fixed - Raw SurrealQL START was replaced by the recorded rank-window algorithm.
- F04-5 - fixed - The stage-1 gate refuses unrecorded behavior and uses data-derived exact refusals for its supported validation cases.
- F04-6 - fixed - Currency dimensions and unsafe-magnitude sums are refused rather than reconstructed from rounded values.
- F04-7 - still-open - The arbitrary 200-group cap is gone and calendar is unclaimed; stock text sorting remains a stage-2 requirement.
- F04-8 - fixed - Second-session acceptance is now an explicit requery, not automatic live refetch.
- F04-9 - fixed - Dates are refused in stage 1, and out-of-range zone arithmetic has a required named refusal in the specification.
- F04-10 - fixed - Relation sub-field grouping is refused and explicitly out of scope; join columns use a target-table check.
- F04-11 - fixed - MULTI_SELECT dimensions remain refused in stage 1; future serving is restricted where quoting is not settled.
- F05-1 - fixed - Unordered cuts and windows are refused instead of returning an engine-selected subset.
- F05-2 - fixed - Projection and per-group record reads were consolidated into one object-table snapshot.
- F05-3 - fixed - Stage 1 refuses every unsupported stored-form conversion rather than guessing raw reference values.
- F05-4 - fixed - Composite/relation Boolean dimensions are refused and group-by access is always OpKind::Aggregate.

## Verdict: ADVISE

BUILD ON IT AFTER FIXES: the single-root engine slice is conservative, but the multi-root comparator, twin success gate, projection budget, and drift digest must be corrected before stage 2 relies on them.

### Blockers

- **F08-1** `eck/corpus/tools/groupby-compare.mjs:218`, `eck/corpus/tools/groupby-compare.mjs:237`, `eck/corpus/tools/groupby-compare.mjs:336` - A successful multi-root response whose first root is an array is classified and compared only through its first data value; a wrong later group-by root can be reported equal. Verify: Add a comparator test with two array-valued roots, change only the second root, and require outcome different. Remedy: Classify and compare every root by response key with its own arguments and ordering class; until then, refuse multi-root group-by comparisons rather than reporting equality.
- **F08-2** `eck/corpus/tools/groupby-twin.mjs:227`, `eck/corpus/tools/groupby-twin.mjs:263`, `eck/corpus/tools/groupby-twin.mjs:271`, `eck/docs/wp/WP-070-group-by.md:133` - The twin can exit zero when mandatory frontend cases are refused or not run, so a successful process does not enforce the specification's must-serve requirement. Verify: Run one frontend negative control that refuses and another with a required credential absent; both runs must exit nonzero. Remedy: Fail on every not-run case and, whenever frontend cases are selected, require exactly the expected 24 cases with every outcome equal; include not-run in the frontend report.
- **F02-1** (prior, fixed) `eck/docs/wp/WP-070-group-by.md:53` - Separate transactions for group membership, record hydration and relations can return a response that combines incompatible row versions.
- **F02-2** (prior, fixed) `eck/docs/wp/WP-070-group-by.md:72` - Sorting groups by raw value before an unordered cut can change the returned group membership, and an aggregate tie crossing a cut creates the same problem.
- **F02-3** (prior, fixed) `eck/docs/wp/WP-070-group-by.md:47` - The proposed projection overflow refusal requires a table read, which conflicts with the fixed zero-table refusal invariant.
- **F03-1** (prior, fixed) `eck/docs/wp/WP-070-group-by.md:45` - The projection and node reads can combine groups and aggregates from one store state with nodes from another, producing an answer that never represented one request snapshot.
- **F03-2** (prior, fixed) `eck/docs/wp/WP-070-group-by.md:69` - The canonical store loses empty-versus-null information required by some recorded array aggregates, so Decision 6 cannot always compute the reference answer from its projection.
- **F05-1** (prior, fixed) `eck/docs/wp/WP-070-group-by.md:72` - Decisions 7 and 3 substitute an engine order for an order the recordings call undefined, then cut. The resulting proper subset is a different answer: limits.none is class C and keeps 50 of 599 company-name groups, limits.people.email.default is class C and keeps 50 of 1,200 groups, and records.noorder.1 is class D and keeps an unordered page of 10 records. Set comparison does not make that subset contract-free.

### Unproven scenarios

- No tests, comparator runs, live twin runs or merged-tree commands were executed in this read-only consultation.
- The worker-reported SurrealDB snapshot and concurrent-write results were read but not independently reproduced.
- The store-call net's complete permission corpus and capacity behavior were not executed here.
- Normal reference writes that change values without updatedAt were not demonstrated; finding #4 identifies the uncovered digest semantics rather than a confirmed reference write path.

### First-run checklist (observable)

_(none)_
