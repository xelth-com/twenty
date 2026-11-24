# Handoff 12 - Kimi (kimi): core-contract-r2-kimi

Date: 2026-11-24 13:13 local. Author: Kimi (kimi) (model kimi-code/k3.1-pro, effort tier in the model id), kimi-cli (version unknown).
Reviewer: kimi :: kimi-code/k3.1-pro [kimi] (provider from roster, model from roster; engine kimi (C:\Users\Dmytro\.kimi-code\bin\kimi.exe); provider fingerprint 282da20c8e15; harness kimi-cli (version unknown)).
Preflight: ok: signed in (~/.kimi-code/credentials) - Kimi Code plan (managed oauth).
Effort: nothing sent (requested xhigh, mapping model-tier, by caps-v1: engine kimi, the tier is part of the model id; not confirmed by the provider). Consultation id: 35d024e4-d061-451a-be7e-43de6a650bf7.
Invocation: `codex-consult.ps1` (mode: new, sandbox: read-only, purpose: core-contract). Argv: `kimi -p Your brief is the file C:\Users\Dmytro\AppData\Local\Temp\codex-consult-prompt-48748a35d3ce4bed9c5ca81bcfefcb28.txt. Read it completely first, then follow it; answer in the format it requires. --output-format stream-json -m kimi-code/k3.1-pro` (a pointer to the prompt file, inline in argv: --prompt).
Isolation: the reviewer ran in a throwaway git worktree `C:\Users\Dmytro\AppData\Local\Temp\c3-kimi-wt-f5cc9f7b1ceb4df59e1895be7047b9e8` of HEAD 3c788dad3137 (removed after the run).
Parent thread: (none - new thread). Result thread: `session_efe2d44f-f70a-4b40-b8e1-db72f5856262` (source: events).
Brief: `eck/collab/wp-070/handoffs/10-fable-core-contract-r2.md` (sha256 0aec8856d482). Reviewed: 3c788dad31, base 3c788dad313765ad08e2c618c3cc953fcdcb8c96, tree sha256 335bff9d7d53, 0 changed files.
Bridge outcome: usable reply. Wall time: 693.9 s. Tokens: not reported by kimi.
Engine turns: 1.
Warnings: routing: no lab known for #16 grok :: grok-4.7 [grok] (its model id has no known vendor prefix) - it counts as a lab of its own; give its roster entry a "lab".
Timeout: 2400 s (the default of purpose core-contract); continuation after a timeout kill: up to 900 s.
Verdict: ADVISE - BUILD ON IT AFTER FIXES: the engine repairs are sound, but two oracle gaps and the remaining mixed-validation-root path should be closed before stage 2 relies on this core. Findings: 1 blocker, 1 major, 0 minor, 0 note (F12-1..F12-2, tracked in `findings.json`). Structured reply (prompt-only transport): `handoffs/12-kimi-core-contract-r2-kimi.reply.json`.
Raw event stream: `handoffs/12-kimi-core-contract-r2-kimi.events.jsonl`.
Verbatim reply follows.

---

**Verdict: BUILD ON IT AFTER FIXES.**

## Q1 — round-1 findings

F08-1 through F08-4 are resolved. The per-id statuses below record the complete review. In summary, the other resolved findings are F02-1..9, F02-11..13, F03-1..9, F04-1..6, F04-8..11, F05-1..4, F07-1, F07-3, F07-5..11, F09-1..4 and F09-6.

Four claims are not fully resolved:

- **F07-2, partly:** failed, incomplete and narrow reference digests are fixed, but `eck/docs/notes/group-by.md:330` explicitly says the imported side is not digested. Local freshness remains an import assumption.
- **F07-4, partly:** every root is now compared, and mixed permission denial is guarded at `eck/crates/crm-exec/src/lib.rs:372`. However, validation roots are deliberately marked `Open` at `:364-365`, then returned through the common execution loop at `:379-405`; a validation answer can still accompany another root's store-backed answer.
- **F02-10 / F04-7:** stock text record sorting remains refused at `eck/crates/crm-core/src/group_by.rs:650-653`; it is required by stage 3.
- **F09-5 / F09-7:** unchanged by explicit decision: self-relation loading remains inherited list behavior, and unknown node/pageInfo fields remain refused until stage 2.

## Q2 — defects in stage 1b

I found no defect in the item-8 retry: `run_group_by` has exactly two attempts (`eck/crates/crm-exec/src/group_by.rs:276-289`), each attempt performs its own single object read, only a completed coherent answer is returned, and a second contradiction becomes `group-by (consistency)`. No first-attempt answer leaks.

The projection includes the id, dimension, sums, record-order keys and every root-node stored key or join key (`:88-123`). The target permission probe runs before either attempt (`:270-278`; `eck/crates/crm-exec/src/access.rs:344-367`) and its denial test observes zero store reads.

Two oracle defects are filed below: finding #1 is introduced by deriving digest dependencies from the **recorded** class; finding #2 is the broader not-run hole retained by the new verdict. Neither was executed here; both follow directly from the control flow.

## Q3 — REST decision

The decision is sound as scoped. The twin permits GET only below `/rest/` (`eck/corpus/tools/groupby-twin.mjs:167-175`), and the comparator requires HTTP 404, `data:null`, exactly one error, exact error/extension keys, `eck_unsupported`, and the native message prefix (`eck/corpus/tools/groupby-compare.mjs:288-301`). GraphQL refusals still require 200. I found no wrong-envelope acceptance in that path.

## Q4 — stage 2

Fix findings #1 and #2, close or explicitly refuse mixed validation/executable roots (F07-4), and pin imported-side freshness before treating the full twin as acceptance evidence. Then extend the plan to typed dimension vectors and general aggregate/group-order terms. Build explicit group ordering with boundary-tie tests and text record ordering first; the latter is needed by the stock board.

## Requested checks

- **RC1** — Repository root; workspace-write. Add negative controls for findings #1 and #2, then run `node --test eck/corpus/tools/groupby-compare.test.mjs eck/corpus/tools/groupby-twin.test.mjs`; both invalid runs must exit nonzero. Budget: 20 minutes.
- **RC2** — Repository root; workspace-write. Add a mixed valid-list/invalid-group-by traced test and run `cargo test -p crm-exec --test store_calls`; require a named pre-store refusal or the recorded composed envelope. Budget: one test.
- **RC3** — Repository root; read-only record data, workspace-write report. Against disposable endpoints run `node eck/corpus/tools/groupby-twin.mjs --key-file <reference-key> --ours-key-file <our-key> --cases all --report <report>` after fixes; require 24/24 frontend equal, zero different, zero not-run, zero credential failures and stable complete digests. Budget: 45 minutes.
- **RC4** — Repository root; workspace-write. Run `cargo test -p crm-core -p crm-exec -p crm-gateway` on the merged fixes; all targets must pass. Budget: 30 minutes.

---

### Findings

- **F12-1** [blocker] `eck/corpus/tools/groupby-twin.mjs:201`, `eck/corpus/tools/groupby-twin.mjs:218`, `eck/corpus/tools/groupby-verdict.mjs:187` - A case recorded as class A receives no dependency digest even when its live reference answer has become a successful row-reading answer. If ours equals that live answer, the case remains equal despite movement, and recording drift is only reported, so the twin can certify an answer without the required before/after dependency evidence. Trigger: A recorded validation or permission error becomes a successful live response, ours matches it, and an object read by that response changes during the run. Evidence: read-code: Dependency objects are fixed to an empty list from row.class A before execution; live classification happens later and does not update that list.; read-code: Movement uses only result.objects; equal becomes void only for those objects, while drift does not add a failure. Verify: Run the real twin against stubs where a class A recording produces a successful live answer on both sides and the corresponding object digest moves; require a void, nonzero run rather than equal. Remedy: Derive potential dependencies independently of recorded class, or skip digestion only after establishing that the live answer is itself an error that reads no rows; propagate live dependency objects into the verdict.
- **F12-2** [major] `eck/corpus/tools/groupby-verdict.mjs:202`, `eck/corpus/tools/groupby-verdict.mjs:209`, `eck/corpus/tools/groupby-twin.mjs:214` - The full twin can still exit zero with non-frontend cases not run. The verdict collects notRun but adds no failure for it; only frontend not-run outcomes fail, leaving stage 2's 763-case run able to report success without executing every selected case. Trigger: At least one non-frontend selected case lacks a usable credential while every frontend case is served and equal and no other failure occurs. Evidence: read-code: notRun is populated, but failures include differences, digest problems, credentials and frontend conditions only.; read-code: Missing credentials set outcome not run, and process.exitCode comes directly from this verdict. Verify: Call judge with a complete successful frontend result plus one non-frontend not-run result, or run the stub twin with that credential arrangement; require nonzero exit and a reported failure. Remedy: Add any nonempty notRun list to failures whenever those cases were selected, while retaining the separate tally and reason.

### Prior findings

- F02-1 - fixed - Root grouping, aggregates and nodes share one read; the grouped-target contradiction now retries or refuses.
- F02-2 - fixed - Undecided group cuts are refused.
- F02-3 - fixed - Capacity refusal is explicitly post-read; validation and permission refusals remain pre-store.
- F02-4 - fixed - Per-group scans are gone and projected bytes are bounded as executor rows are taken.
- F02-5 - fixed - Recorded offsets use the Rust rank window.
- F02-6 - fixed - PageInfo-only selections retain null cursors.
- F02-7 - fixed - The recorded-capability plan gate, not the port alone, decides service; exact deferred leniency is tracked separately.
- F02-8 - fixed - Group-by is Aggregate and record order is inspected only with edges.
- F02-9 - fixed - Totals-only freshness was replaced by dependency digests; the imported-side residue remains under F07-2.
- F02-10 - still-open - Variable-aware classification is fixed; stock text sorting remains a stage-2/stage-3 requirement.
- F02-11 - fixed - Calendar acceptance is explicitly excluded.
- F02-12 - fixed - Second-session freshness requires an explicit requery.
- F02-13 - fixed - All classes are counted and frontend refusals, skips and credential failures now fail.
- F03-1 - fixed - No second root hydration read remains.
- F03-2 - fixed - Operations dependent on empty-versus-null remain refused.
- F03-3 - fixed - The served integer subset has order-independent exact accumulation.
- F03-4 - fixed - Per-group id-binding reads were removed.
- F03-5 - fixed - The 763-case, class-aware acceptance oracle is used.
- F03-6 - fixed - Explicit unnest is refused.
- F03-7 - fixed - Dates remain refused in stage 1; exact zone validation precedes future bucketing.
- F03-8 - fixed - Totals-only freshness was replaced; imported-side verification remains under F07-2.
- F03-9 - fixed - Calendar is no longer claimed.
- F04-1 - fixed - Frontend comparison is class-aware rather than byte-for-byte.
- F04-2 - fixed - Counts and aggregates are compared, and served sums use the exact bounded subset.
- F04-3 - fixed - The split root snapshot was removed.
- F04-4 - fixed - Raw SurrealQL START coercion is no longer used.
- F04-5 - fixed - The specification and plan gate now refuse unrecorded behavior rather than claiming port coverage.
- F04-6 - fixed - Unsafe-magnitude values and sums are refused.
- F04-7 - still-open - Text record ordering remains refused and must be implemented for the stock board gesture.
- F04-8 - fixed - Acceptance requires a second-session requery, not automatic live refetch.
- F04-9 - fixed - Out-of-range zone arithmetic has a named-refusal contract; dates are not yet served.
- F04-10 - fixed - Relation sub-field grouping is explicitly refused and out of scope.
- F04-11 - fixed - MULTI_SELECT remains refused; no naive literal synthesis is served.
- F05-1 - fixed - Undecided cuts are refused.
- F05-2 - fixed - Projection and pages use one object-table result.
- F05-3 - fixed - Unsupported stored-form conversions remain outside the served slice.
- F05-4 - fixed - Composite/relation booleans are refused and access is Aggregate.
- F07-1 - fixed - Only tied runs are unordered; strict boundaries and other groups remain ordered.
- F07-2 - still-open - Reference digest failure, completeness and coverage are fixed; the imported side is still not digested.
- F07-3 - fixed - The original required-frontend and credential claims are fixed; broader non-frontend skips are finding #2.
- F07-4 - still-open - All roots are compared and mixed permission denial is guarded, but mixed validation/executable roots still run together.
- F07-5 - fixed - Grouped-target contradiction causes one fresh retry, then a named consistency refusal.
- F07-6 - fixed - Strict value and absolute-sum bounds remove the identified order and import rounding paths.
- F07-7 - fixed - GraphQL and REST refusals require their complete respective envelopes.
- F07-8 - fixed - Page endpoints must match each answer's own first and last edges.
- F07-9 - fixed - The read is projected and the executor drops remaining rows once the byte budget is exceeded.
- F07-10 - fixed - Target readability is enforced separately before any store call.
- F07-11 - fixed - Only active ordinary many-to-one join columns are admitted.
- F08-1 - fixed - Every data root is compared with its own order classification.
- F08-2 - fixed - Mandatory frontend refusals, skips and credential failures now fail.
- F08-3 - fixed - Whole-document selection was replaced by the planned projection.
- F08-4 - fixed - Dependencies are schema-derived and complete value digests replace timestamp/id fallbacks.
- F09-1 - fixed - A frontend named refusal now produces a nonzero verdict.
- F09-2 - fixed - The retry/refusal state machine prevents the contradictory join-key answer.
- F09-3 - fixed - Second and later roots are compared.
- F09-4 - fixed - Movement no longer removes a difference; failed digests void the run.
- F09-5 - still-open - Deliberately unchanged: node self-relations use the list loader in later reads.
- F09-6 - fixed - Values at or beyond 2^53 and potentially order-dependent sums are refused.
- F09-7 - still-open - Deliberately deferred to stage 2: unknown node/pageInfo fields are still refused rather than null.

## Verdict: ADVISE

BUILD ON IT AFTER FIXES: the engine repairs are sound, but two oracle gaps and the remaining mixed-validation-root path should be closed before stage 2 relies on this core.

### Blockers

- **F12-1** `eck/corpus/tools/groupby-twin.mjs:201`, `eck/corpus/tools/groupby-twin.mjs:218`, `eck/corpus/tools/groupby-verdict.mjs:187` - A case recorded as class A receives no dependency digest even when its live reference answer has become a successful row-reading answer. If ours equals that live answer, the case remains equal despite movement, and recording drift is only reported, so the twin can certify an answer without the required before/after dependency evidence. Verify: Run the real twin against stubs where a class A recording produces a successful live answer on both sides and the corresponding object digest moves; require a void, nonzero run rather than equal. Remedy: Derive potential dependencies independently of recorded class, or skip digestion only after establishing that the live answer is itself an error that reads no rows; propagate live dependency objects into the verdict.
- **F02-1** (prior, fixed) `eck/docs/wp/WP-070-group-by.md:53` - Separate transactions for group membership, record hydration and relations can return a response that combines incompatible row versions.
- **F02-2** (prior, fixed) `eck/docs/wp/WP-070-group-by.md:72` - Sorting groups by raw value before an unordered cut can change the returned group membership, and an aggregate tie crossing a cut creates the same problem.
- **F02-3** (prior, fixed) `eck/docs/wp/WP-070-group-by.md:47` - The proposed projection overflow refusal requires a table read, which conflicts with the fixed zero-table refusal invariant.
- **F03-1** (prior, fixed) `eck/docs/wp/WP-070-group-by.md:45` - The projection and node reads can combine groups and aggregates from one store state with nodes from another, producing an answer that never represented one request snapshot.
- **F03-2** (prior, fixed) `eck/docs/wp/WP-070-group-by.md:69` - The canonical store loses empty-versus-null information required by some recorded array aggregates, so Decision 6 cannot always compute the reference answer from its projection.
- **F05-1** (prior, fixed) `eck/docs/wp/WP-070-group-by.md:72` - Decisions 7 and 3 substitute an engine order for an order the recordings call undefined, then cut. The resulting proper subset is a different answer: limits.none is class C and keeps 50 of 599 company-name groups, limits.people.email.default is class C and keeps 50 of 1,200 groups, and records.noorder.1 is class D and keeps an unordered page of 10 records. Set comparison does not make that subset contract-free.
- **F07-1** (prior, fixed) `eck/corpus/tools/groupby-compare.mjs:205` - A tie discards enforceable ordering constraints. One tied pair makes every group's edges unordered, and one tied group pair makes the entire group list unordered.
- **F07-2** (prior, still-open) `eck/docs/wp/WP-070-group-by.md:128` - Equal pre- and post-run digest objects can represent failed, incomplete or weak reads. The twin also leaves the imported side outside its digest check.
- **F07-3** (prior, fixed) `eck/docs/wp/WP-070-group-by.md:133` - The twin can exit successfully with required frontend cases refused or unrun. Its credential check also misses HTTP auth failures outside two GraphQL error strings.
- **F07-4** (prior, still-open) `eck/crates/crm-core/src/classify.rs:221` - The gateway executes distinct roots together while the success comparator checks only the first root. A recorded validation error in one root can also be combined with another root's record read and response.
- **F07-5** (prior, fixed) `eck/crates/crm-exec/src/group_by.rs:205` - A foreign-key group can expose its target ID while an edge's selected scalar key is null, because target validation and relation-based node shaping use separate reads.
- **F07-6** (prior, fixed) `eck/crates/crm-core/src/group_by.rs:865` - The integer sum gate proves exact arithmetic for the encountered local prefixes only. This leaves a reference-order risk for NUMBER and an independent provenance risk for amountMicros imported through a rounded number.
- **F07-7** (prior, fixed) `eck/corpus/tools/groupby-compare.mjs:275` - The oracle can classify a malformed or partially successful response as a valid named refusal before checking HTTP status or the refusal envelope.
- **F08-1** (prior, fixed) `eck/corpus/tools/groupby-compare.mjs:218` - A successful multi-root response whose first root is an array is classified and compared only through its first data value; a wrong later group-by root can be reported equal.
- **F08-2** (prior, fixed) `eck/corpus/tools/groupby-twin.mjs:227` - The twin can exit zero when mandatory frontend cases are refused or not run, so a successful process does not enforce the specification's must-serve requirement.
- **F09-1** (prior, fixed) `eck/corpus/tools/groupby-twin.mjs:271` - The twin exits 0 when every mismatch is an eck_unsupported refusal, so refusing the 24 must-serve frontend cases does not fail the run that stage 2 will treat as the proof.
- **F09-2** (prior, fixed) `eck/crates/crm-core/src/select.rs:1103` - Grouping by a join column and selecting that relation can show an edge whose own join key was nulled from a later target read, while groupByDimensionValues still holds the id from the object snapshot.

### Unproven scenarios

- No diff, tests or live twin were run in this read-only consultation; worker-reported results were not reproduced.
- The full 763-case twin after the REST decision and the browser run remain unobserved.
- No actual class-A-to-success live transition or non-frontend missing-credential run was observed; the findings establish the code paths.
- Reference behavior for a caller forbidden to read a grouped target remains unrecorded; the implementation conservatively refuses it.
- Peak store-side allocation and local imported-store drift were not measured.

### First-run checklist (observable)

_(none)_
