# Handoff 17 - Kimi (kimi): acceptance-kimi

Date: 2026-11-24 19:01 local. Author: Kimi (kimi) (model kimi-code/k3.1-pro, effort tier in the model id), kimi-cli (version unknown).
Reviewer: kimi :: kimi-code/k3.1-pro [kimi] (provider from roster, model from roster; engine kimi (C:\Users\Dmytro\.kimi-code\bin\kimi.exe); provider fingerprint 282da20c8e15; harness kimi-cli (version unknown)).
Preflight: ok: signed in (~/.kimi-code/credentials) - Kimi Code plan (managed oauth).
Effort: nothing sent (requested high, mapping model-tier, by caps-v1: engine kimi, the tier is part of the model id; not confirmed by the provider). Consultation id: 123e6c67-1795-442b-acd6-acc735ec5d33.
Invocation: `codex-consult.ps1` (mode: new, sandbox: read-only, purpose: acceptance). Argv: `kimi -p Your brief is the file C:\Users\Dmytro\AppData\Local\Temp\codex-consult-prompt-cd82d338a39845469e7139e0a76342e1.txt. Read it completely first, then follow it; answer in the format it requires. --output-format stream-json -m kimi-code/k3.1-pro` (a pointer to the prompt file, inline in argv: --prompt).
Isolation: the reviewer ran in a throwaway git worktree `C:\Users\Dmytro\AppData\Local\Temp\c3-kimi-wt-162e434aa4b5405cafb6d623e83978bb` of HEAD 2c66c30fa412 (removed after the run).
Parent thread: (none - new thread). Result thread: `session_c58d09e1-a1c6-436f-9155-53805bfd1257` (source: events).
Brief: `eck/collab/wp-070/handoffs/15-fable-acceptance.md` (sha256 62a881bc6cbd). Reviewed: 2c66c30fa4, base 2c66c30fa4128c8f5bf5aae13335f5a1de115510, tree sha256 1e9383a5ddc0, 0 changed files.
Bridge outcome: usable reply. Wall time: 270.3 s. Tokens: not reported by kimi.
Engine turns: 1.
Warnings: routing: no lab known for #16 grok :: grok-4.7 [grok] (its model id has no known vendor prefix) - it counts as a lab of its own; give its roster entry a "lab".
Timeout: 3600 s (the default of purpose acceptance); continuation after a timeout kill: up to 900 s. Range: `d9509c322b^1..3d5e903e58` - the range changes 63 files, 31433 lines (30386 insertions, 1047 deletions).
Verdict: HOLD - The mandatory browser and post-2c merged verification have not run, and the zone and ordering-oracle gaps prevent the reported twin tally from proving every served answer. Findings: 1 blocker, 2 major, 0 minor, 0 note (F17-1..F17-3, tracked in `findings.json`). Structured reply (prompt-only transport): `handoffs/17-kimi-acceptance-kimi.reply.json`.
Raw event stream: `handoffs/17-kimi-acceptance-kimi.events.jsonl`.
Verbatim reply follows.

---

## Q1 — Served answers

I found no newly proven deterministic wrong answer in the targeted static review. The earlier two-snapshot defect is repaired by one projected object-table read (`eck/crates/crm-exec/src/group_by.rs:346`), with grouping, aggregates, ranking and windows in Rust. Cuts, offsets, cursors, dimensions and validation are conservatively refused where unsettled.

Two qualifications: finding #2 shows that a wrong group order could pass the twin for the already served `order.opp.agg.sum.asc` input; finding #3 leaves date buckets unproven for accepted zones with transitions outside the generator's samples. Neither proves that current output is wrong.

## Q2 — Validation and permissions

Static inspection supports invariants 3 and 4. Group-by reference errors are instantiated from `compat/group-by-rules.json` through `refusal_entry` (`eck/crates/crm-core/src/group_by.rs:76`, `:101`), including duplicate roots. All roots are prepared before execution, validation answers bypass permission evaluation, and access is decided before the first store call (`eck/crates/crm-exec/src/lib.rs:328`, `:349`, `:371`). Foreign-key target permission is also checked before reading (`eck/crates/crm-exec/src/group_by.rs:314`). Capacity refusals intentionally remain post-read and are not validation/permission refusals.

I found no new hand-written served group-by sentence, reversed order check, or validation/permission read.

## Q3 — Zones

The exact-spelling gate and explicit `unstable` refusal are sensible, but the 2022a-equivalence proof is not exhaustive. `unstable()` compares 2021 with only 2026, 2028 and 2030, at January/July offsets plus transition signatures (`eck/corpus/tools/probe-groupby-zones.mjs:53`, `:75`). Yet accepted zones serve instants throughout 1970–2100 (`eck/crates/crm-exec/src/zones.rs:52`). A one-off or historical revision outside those samples can therefore be admitted. For example, `Asia/Beirut` is accepted and not listed unstable; this is a candidate for checking its 2023 transitions, not an asserted mismatch.

## Q4 — Can the twin hide a difference?

Yes. The classifier reads an aggregate order key only from the selected response (`eck/corpus/tools/groupby-compare.mjs:196`). For `orderBy aggregate.sumAmountAmountMicros` with only `totalCount` and dimensions selected, every key is unknown, so all groups are considered tied. The committed `order.opp.agg.sum.asc` is consequently class C (`eck/contract/v2.59.3/group-by/twin-cases.json:4221`), and reversing its groups compares equal. Thus the oracle does not prove the decided order it claims to exercise. The same mechanism can hide record order when an order key is absent from selected nodes.

## Q5 — Missing before done

- **Blocker:** stage 3's browser run and the second full merged-tree verification are explicitly not run (`eck/collab/wp-070/handoffs/15-fable-acceptance.md:58`). Boards must demonstrate cards, figures, scrolling, text sorting, drag, explicit second-session requery and grouped-table counts.
- Fix findings #2 and #3, then rerun the complete twin.
- F02-4/F07-9/F08-3 remain narrowly open: projection is fixed, but `Store::read` returns the complete result before the byte loop (`eck/crates/crm-exec/src/group_by.rs:357`, `:372`), so the 64 MiB check still does not bound store/result materialization.

Coverage was targeted, not all 63 changed files or every recording: named documents, group-by core/executor, zones, access, comparator/twin and relevant tests were read. No commands or tests were run under the consultation restrictions.

## Requested checks

- **RC1** — Working directory `eck`; read-only; run `node --input-type=module -e 'import fs from "node:fs"; import {classify,compare} from "./corpus/tools/groupby-compare.mjs"; const r=JSON.parse(fs.readFileSync("contract/v2.59.3/group-by/order/order.opp.agg.sum.asc.json","utf8")); const a=structuredClone(r.response); a.body.data.opportunitiesGroupBy.reverse(); console.log(classify(r).class,compare(r.response,a,classify(r)));'`. `C` plus `equal` confirms finding #2. Budget 5 minutes.
- **RC2** — Working directory `eck`; workspace-write; exhaustively diff every 2022a transition against the committed 2025b data for every accepted zone over 1970–2100, including `Asia/Beirut` in 2023. Every mismatch must be refused or corrected. Budget 1 hour; settles finding #3.
- **RC3** — Working directory `eck`; workspace-write locally and read-only on the reference; run all merged workspace tests, fmt, clippy, fork guard, store-call net and the unfiltered 763-case live twin on a fresh import. Require zero failures/different/void/drift/not-run/credential outcomes and 24/24 frontend equal. Budget 90 minutes; finding #1.
- **RC4** — Working directory `eck`; workspace-write in a disposable browser workspace; execute every stage-3 gesture, including text sort and explicit second-session requery. Require visible cards and figures to match after each gesture. Budget 45 minutes; finding #1.
- **RC5** — Working directory `eck`; workspace-write; run an instrumented-store case with wide projected values above 64 MiB and record peak allocation before refusal. This settles F07-9/F08-3. Budget 30 minutes.

---

### Findings

- **F17-1** [blocker] `eck/collab/wp-070/handoffs/15-fable-acceptance.md:58`, `eck/docs/wp/WP-070-group-by.md:259` - The package does not meet its own acceptance criteria because the browser stage and a second complete verification of the merged tree after stage 2c have not run. Trigger: WP-070 is accepted on the current evidence alone. Evidence: read-code: The handoff explicitly says the browser has not run since stage 1 and no second full merged-tree verification followed stage 2c.; read-code: Whole-package acceptance requires the browser run and complete checks. Verify: Run RC3 and RC4 and require every mandatory result and visible browser gesture to pass. Remedy: Complete the full merged verification and stage-3 browser run before acceptance; investigate any discrepancy rather than accepting the reported earlier-stage results.
- **F17-2** [major] `eck/corpus/tools/groupby-compare.mjs:196`, `eck/corpus/tools/groupby-compare.mjs:211`, `eck/contract/v2.59.3/group-by/order/order.opp.agg.sum.asc.json:23`, `eck/contract/v2.59.3/group-by/twin-cases.json:4222` - The twin treats a decided aggregate order as unordered whenever that aggregate is not selected, so reversed groups in the served order.opp.agg.sum.asc case compare equal. Trigger: The engine returns the correct five groups and values for order.opp.agg.sum.asc but reverses their order. Evidence: read-code: groupKeyValue returns undefined for an unselected aggregate; tiesOf therefore marks every neighbouring pair tied.; read-code: The request orders by sumAmountAmountMicros but does not select it, and the committed classification is C with groupsOrdered false. Verify: Run RC1; require the reversed negative control to be different rather than equal. Remedy: Record decided-order semantics independently of selected response fields, using independently obtained aggregate values or an exact-order fixture; apply the same fix to unselected record-order keys.
- **F17-3** [major] `eck/corpus/tools/probe-groupby-zones.mjs:53`, `eck/corpus/tools/probe-groupby-zones.mjs:75`, `eck/crates/crm-exec/src/zones.rs:67`, `eck/compat/group-by-zones.json:236` - The zone stability test does not establish that accepted zones use the reference's 2022a rules throughout the served 1970–2100 interval. Trigger: An accepted zone has a one-off or historical transition revision outside 2021, 2026, 2028 and 2030, and a row is grouped near that local midnight. Evidence: read-code: Stability samples only four years and January/July offsets; no exhaustive transition comparison is made.; read-code: Every accepted, non-unstable zone uses 2025b offsets; Asia/Beirut is accepted and absent from unstable. Verify: Run RC2 and compare all transition instants and offsets, not sampled annual signatures. Remedy: Use pinned 2022a-compatible offset data or exhaustively mark every differing zone unstable; add negative controls for one-off and historical changes.

### Prior findings

- F02-1 - fixed - One projected object-table read now feeds grouping, aggregates and records.
- F02-2 - fixed - Undecided group and record cuts are refused.
- F02-3 - fixed - Capacity reads are explicitly distinguished from zero-read validation and permission refusals.
- F02-4 - still-open - Per-group scans are gone, but complete store-result materialization still precedes the byte check.
- F02-5 - fixed - The recorded rank window, including -1 and fractional offsets, is implemented in Rust.
- F02-6 - fixed - PageInfo without edges receives null cursors.
- F02-7 - fixed - Recorded validation is gated and emitted from the derived data file.
- F02-8 - fixed - Group-by uses Aggregate access; record-order fields are considered only with edges.
- F02-9 - fixed - Fresh live comparison now uses full dependency digests rather than totals.
- F02-10 - fixed - Text record ordering uses the reference collation; variables are resolved by the classifier.
- F02-11 - fixed - Calendar support and browser acceptance are explicitly out of scope.
- F02-12 - fixed - Stage 3 requires an explicit second-session requery.
- F02-13 - fixed - All 763 A–D cases are counted and frontend refusals fail the verdict.
- F03-1 - fixed - Projection and node values share one object-table snapshot.
- F03-2 - fixed - Empty-versus-null-dependent list operations are refused.
- F03-3 - fixed - Unsafe numeric accumulation is refused; admitted sums use exact integer totals.
- F03-4 - fixed - The per-group id-IN query design was removed.
- F03-5 - fixed - Classes and comparators now include counts, aggregates and records.
- F03-6 - fixed - Explicit unnest is gated by recorded capability.
- F03-7 - fixed - Recorded exact zone spellings are checked before bucketing.
- F03-8 - fixed - Totals-only freshness was replaced by live dependency digests.
- F03-9 - fixed - Calendar is explicitly not claimed.
- F04-1 - fixed - Frontend answers use class-aware comparison and must be served.
- F04-2 - fixed - Aggregate payloads are compared and unsafe accumulation is refused.
- F04-3 - fixed - The second object-table read was removed.
- F04-4 - fixed - Offset coercion and clipping are implemented explicitly.
- F04-5 - fixed - The remaining recorded validation sentences and order-before-permission behavior are implemented.
- F04-6 - fixed - Unrecoverable bigint dimensions and aggregates are refused.
- F04-7 - fixed - Text sorting is served, the group cap is gone and calendar is out of scope.
- F04-8 - fixed - Second-session acceptance now means explicit requery, not automatic refetch.
- F04-9 - fixed - Out-of-range zone arithmetic becomes a named refusal.
- F04-10 - fixed - Relation sub-field grouping is refused; only supported foreign keys are served.
- F04-11 - fixed - Only bare-word multi-select literals are served.
- F05-1 - fixed - Undecided cuts no longer substitute an engine-selected subset.
- F05-2 - fixed - The projection/records snapshot split is removed.
- F05-3 - fixed - Stored-form mismatches now have per-kind conversions or named refusals.
- F05-4 - fixed - Composite/relation booleans are gated and group-by access is Aggregate.
- F07-1 - fixed - Only tied runs, not entire lists, are canonicalized.
- F07-2 - fixed - Digest failures and incomplete reads void the run; full values are hashed.
- F07-3 - fixed - Frontend refusals, missing cases and credential failures produce nonzero verdicts.
- F07-4 - fixed - Every root is compared and mixed validation/executable group-by documents are refused before reads.
- F07-5 - fixed - Join-column relation contradictions trigger one retry and then refusal.
- F07-6 - fixed - Strict integer and magnitude gates prevent admitted order-dependent sums.
- F07-7 - fixed - A refusal requires the complete HTTP and GraphQL envelope.
- F07-8 - fixed - PageInfo endpoints are checked against the page's own first and last edges.
- F07-9 - still-open - The byte check still occurs only after Store::read has materialized the complete result.
- F07-10 - fixed - Foreign-key target readability is checked explicitly before any store call.
- F07-11 - fixed - Only active, non-morph many-to-one join columns are admitted.
- F08-1 - fixed - All data roots are compared.
- F08-2 - fixed - Mandatory frontend refusals and missing runs fail.
- F08-3 - still-open - Whole-document projection is fixed; pre-check store/result allocation remains unbounded by the byte budget.
- F08-4 - fixed - Digests now cover complete object values and argument-reached relations.
- F09-1 - fixed - A wholesale frontend refusal cannot produce a successful twin verdict.
- F09-2 - fixed - The consistency guard covers the grouped relation and its nulled scalar key.
- F09-3 - fixed - Later array-valued roots are compared.
- F09-4 - fixed - Movement no longer removes a case from different.
- F09-5 - fixed - The invariant is explicitly scoped to grouped root rows; list-style self-relations are allowed.
- F09-6 - fixed - Unsafe stored integer sums are rejected before serving.
- F09-7 - fixed - Recorded unknown node and PageInfo leaves are planned as null.
- F12-1 - fixed - Live non-A answers receive dependency checks regardless of recorded class.
- F12-2 - fixed - Any selected not-run case now fails the verdict.
- F14-1 - fixed - Filter/order relations are included and dependency parse failures void affected cases.

## Verdict: HOLD

The mandatory browser and post-2c merged verification have not run, and the zone and ordering-oracle gaps prevent the reported twin tally from proving every served answer.

### Blockers

- **F17-1** `eck/collab/wp-070/handoffs/15-fable-acceptance.md:58`, `eck/docs/wp/WP-070-group-by.md:259` - The package does not meet its own acceptance criteria because the browser stage and a second complete verification of the merged tree after stage 2c have not run. Verify: Run RC3 and RC4 and require every mandatory result and visible browser gesture to pass. Remedy: Complete the full merged verification and stage-3 browser run before acceptance; investigate any discrepancy rather than accepting the reported earlier-stage results.
- **F02-1** (prior, fixed) `eck/docs/wp/WP-070-group-by.md:53` - Separate transactions for group membership, record hydration and relations can return a response that combines incompatible row versions.
- **F02-2** (prior, fixed) `eck/docs/wp/WP-070-group-by.md:72` - Sorting groups by raw value before an unordered cut can change the returned group membership, and an aggregate tie crossing a cut creates the same problem.
- **F02-3** (prior, fixed) `eck/docs/wp/WP-070-group-by.md:47` - The proposed projection overflow refusal requires a table read, which conflicts with the fixed zero-table refusal invariant.
- **F03-1** (prior, fixed) `eck/docs/wp/WP-070-group-by.md:45` - The projection and node reads can combine groups and aggregates from one store state with nodes from another, producing an answer that never represented one request snapshot.
- **F03-2** (prior, fixed) `eck/docs/wp/WP-070-group-by.md:69` - The canonical store loses empty-versus-null information required by some recorded array aggregates, so Decision 6 cannot always compute the reference answer from its projection.
- **F05-1** (prior, fixed) `eck/docs/wp/WP-070-group-by.md:72` - Decisions 7 and 3 substitute an engine order for an order the recordings call undefined, then cut. The resulting proper subset is a different answer: limits.none is class C and keeps 50 of 599 company-name groups, limits.people.email.default is class C and keeps 50 of 1,200 groups, and records.noorder.1 is class D and keeps an unordered page of 10 records. Set comparison does not make that subset contract-free.
- **F07-1** (prior, fixed) `eck/corpus/tools/groupby-compare.mjs:205` - A tie discards enforceable ordering constraints. One tied pair makes every group's edges unordered, and one tied group pair makes the entire group list unordered.
- **F07-2** (prior, fixed) `eck/docs/wp/WP-070-group-by.md:128` - Equal pre- and post-run digest objects can represent failed, incomplete or weak reads. The twin also leaves the imported side outside its digest check.
- **F07-3** (prior, fixed) `eck/docs/wp/WP-070-group-by.md:133` - The twin can exit successfully with required frontend cases refused or unrun. Its credential check also misses HTTP auth failures outside two GraphQL error strings.
- **F07-4** (prior, fixed) `eck/crates/crm-core/src/classify.rs:221` - The gateway executes distinct roots together while the success comparator checks only the first root. A recorded validation error in one root can also be combined with another root's record read and response.
- **F07-5** (prior, fixed) `eck/crates/crm-exec/src/group_by.rs:205` - A foreign-key group can expose its target ID while an edge's selected scalar key is null, because target validation and relation-based node shaping use separate reads.
- **F07-6** (prior, fixed) `eck/crates/crm-core/src/group_by.rs:865` - The integer sum gate proves exact arithmetic for the encountered local prefixes only. This leaves a reference-order risk for NUMBER and an independent provenance risk for amountMicros imported through a rounded number.
- **F07-7** (prior, fixed) `eck/corpus/tools/groupby-compare.mjs:275` - The oracle can classify a malformed or partially successful response as a valid named refusal before checking HTTP status or the refusal envelope.
- **F08-1** (prior, fixed) `eck/corpus/tools/groupby-compare.mjs:218` - A successful multi-root response whose first root is an array is classified and compared only through its first data value; a wrong later group-by root can be reported equal.
- **F08-2** (prior, fixed) `eck/corpus/tools/groupby-twin.mjs:227` - The twin can exit zero when mandatory frontend cases are refused or not run, so a successful process does not enforce the specification's must-serve requirement.
- **F09-1** (prior, fixed) `eck/corpus/tools/groupby-twin.mjs:271` - The twin exits 0 when every mismatch is an eck_unsupported refusal, so refusing the 24 must-serve frontend cases does not fail the run that stage 2 will treat as the proof.
- **F09-2** (prior, fixed) `eck/crates/crm-core/src/select.rs:1103` - Grouping by a join column and selecting that relation can show an edge whose own join key was nulled from a later target read, while groupByDimensionValues still holds the id from the object snapshot.
- **F12-1** (prior, fixed) `eck/corpus/tools/groupby-twin.mjs:201` - A case recorded as class A receives no dependency digest even when its live reference answer has become a successful row-reading answer. If ours equals that live answer, the case remains equal despite movement, and recording drift is only reported, so the twin can certify an answer without the required before/after dependency evidence.

### Unproven scenarios

- The actual stage-3 browser gestures on the merged stage-2c build.
- The complete merged-tree test, fmt, clippy, fork-guard and oracle suite after stage 2c.
- Reference-2022a equivalence for every accepted zone transition from 1970 through 2100.
- Peak store and executor memory for projected results exceeding 64 MiB.
- Whether an actual engine regression in unselected aggregate or record order would be detected after the comparator is repaired.

### First-run checklist (observable)

- [ ] The merged verification reports every required test, fmt, clippy and fork-guard command passing with no skipped group-by targets.
- [ ] The unfiltered live twin selects all 763 A–D cases and reports 0 different, 0 void, 0 drifted, 0 credential failures and 0 not run; all 24 frontend cases are served and equal.
- [ ] Every dependency digest reports ok with complete row counts, and before/after hashes and counts are identical; the report contains no moved objects.
- [ ] The store-call net reports 4,663 cases and 0 wrong, with validation and permission denials showing zero table reads; concurrent-write tests show one root read per attempt, one retry at most, then named refusal.
- [ ] The browser visibly shows Opportunities and Tasks cards and figures, the next column window, text-sorted cards, a dragged card in its new column, the same move after explicit second-session requery, and grouped-table counts.
