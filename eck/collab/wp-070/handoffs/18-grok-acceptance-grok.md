# Handoff 18 - Grok (grok): acceptance-grok

Date: 2026-11-24 19:15 local. Author: Grok (grok) (model grok-4.7, effort high), grok-cli 1.0.77.
Reviewer: grok :: grok-4.7 [grok] (provider from roster, model from roster; engine grok (C:\Users\Dmytro\.grok\bin\grok.exe); provider fingerprint 8c4f8ce6de16; harness grok-cli 1.0.77).
Preflight: ok: signed in (usable reply 0 min ago).
Effort: high sent (requested high, mapping grok-v1, by caps-v1: engine:grok, any model; not confirmed by the provider). Consultation id: 747b3e3b-56be-45cd-9cba-2ed83635fb89.
Invocation: `codex-consult.ps1` (mode: new, sandbox: read-only, purpose: acceptance). Argv: `grok --prompt-file C:\Users\Dmytro\AppData\Local\Temp\codex-consult-prompt-c062990944d142ac9e755c0dc17a74f9.txt --output-format streaming-json -m grok-4.7 --reasoning-effort high --disable-web-search --tools read_file,list_dir,grep --disallowed-tools use_tool,search_tool,write,run_terminal_command --permission-mode dontAsk --no-subagents` (prompt from a file: --prompt-file).
Parent thread: (none - new thread). Result thread: `01a20ebb-3508-7802-ac52-26c24520b3ae` (source: events).
Brief: `eck/collab/wp-070/handoffs/15-fable-acceptance.md` (sha256 62a881bc6cbd). Reviewed: 2c66c30fa4, base 2c66c30fa4128c8f5bf5aae13335f5a1de115510, tree sha256 1e9383a5ddc0, 0 changed files.
Bridge outcome: usable reply. Wall time: 659.1 s. Tokens: in 149989 (cached 4130432), out 43823, reasoning 33434.
Engine turns: 1 (each one a SuperGrok subscription prompt).
Warnings: routing: no lab known for #16 grok :: grok-4.7 [grok] (its model id has no known vendor prefix) - it counts as a lab of its own; give its roster entry a "lab".
Timeout: 3600 s (the default of purpose acceptance); continuation after a timeout kill: up to 900 s. Range: `d9509c322b^1..3d5e903e58` - the range changes 63 files, 31433 lines (30386 insertions, 1047 deletions).
Verdict: HOLD - The serve-or-refuse path matches the decisions I read and I found no demonstrated wrong board value, but the twin still calls a wrong group order equal when the order key is an unselected aggregate, and the stage 3 browser run has not been done on this tree. Findings: 1 blocker, 1 major, 0 minor, 0 note (F18-1..F18-2, tracked in `findings.json`). Structured reply (prompt-only transport): `handoffs/18-grok-acceptance-grok.reply.json`.
Raw event stream: `handoffs/18-grok-acceptance-grok.events.jsonl`.
Verbatim reply follows.

---

## Q1
I did not find a served path that builds a value the recordings define and then returns a different one. An undecided cut, a null list (the store cannot separate it from an empty list), a multi-select option that is not a bare word, an `amountMicros` that is not an exact integer below 2^53, address latitude and longitude, a relation sub-field, `NONE` of a date-time, an unstable or unknown zone, a non-terminating currency or rating average, and a non-null `viewId` are refused by name. The 24 board replays keep five stages and select `position` on the node, so the comparator can see their group set and their record order.

The served request whose order the comparator cannot see is `order.opp.agg.sum.asc`. I did not execute it, so I cannot say the engine's order is wrong. Finding 1.

## Q2
The sentences I traced are filled from `compat/group-by-rules.json` by `refusal_entry` (`eck/crates/crm-core/src/group_by.rs:101`). An order or argument refusal is `Planned::Answer`. `rejected()` is then true, so `decide` is skipped (`eck/crates/crm-exec/src/lib.rs:271`, `:371`), and `prepare_group_by` returns with `access: None` before `Store::read` (`eck/crates/crm-exec/src/group_by.rs:220`). A filter sentence returns from `run_group_by` before the read (`:311`). Permission is `decide` before any read (`lib.rs:328`). Two reference sentences in one request become `group-by (validation-order)` (`group_by.rs:1036`).

A capacity refusal follows the one allowed read (`crm-exec/src/group_by.rs:357`). I did not re-run the store-call net. `view_not_uuid` still emits the recorded PostgreSQL uuid sentence (`group_by.rs:870`); stage 2c kept that one internal error because it names no schema.

## Q3
Spellings are sound. `PortZones::lookup` (`eck/crates/crm-exec/src/zones.rs:67`) returns the recorded invalid-zone answer only for the probed refused list, serves a name only when it is accepted, absent from `unstable`, and `resolve_zone` returns that exact id, and refuses every other spelling by name. `Europe/Kyiv` is not a zone; `GMT0` is unsettled (`zones.rs:118`). Day-of-week, month-of-year, quarter-of-year, and every `DATE` bucket ignore the zone (`eck/crates/crm-core/src/group_by/date.rs:321`). An instant outside the port data fails `offset_at` and is refused by name.

Stability is inferred inside the 2025b file. `unstable()` (`eck/corpus/tools/probe-groupby-zones.mjs:75`) calls a zone stable when the 2021 transition signature equals the signatures for 2026, 2028 and 2030. That is a comparison inside one file, not against tzdata 2022a. A historical correction already present in the 2025b file, or a transition those three years miss, stays servable and can bucket wrong. The stage notes leave this open (`eck/docs/notes/group-by.md:568`). The worker's live twin is the evidence that the recorded instants in the served zones matched. I did not re-run it.

## Q4
Yes, for an order key the response does not contain. `tiesOf` (`eck/corpus/tools/groupby-compare.mjs:212`) marks neighbours tied when no order key has two defined values that differ. `groupKeyValue` (`:197`) reads an aggregate only when the group object has that field. `order.opp.agg.sum.asc` selects `totalCount` and `groupByDimensionValues` only (`eck/contract/v2.59.3/group-by/order/order.opp.agg.sum.asc.json:23`), so `twin-cases.json:4222` records class C, and `compareGroups` (`:417`) compares the five groups as a set. The reverse order compares equal. Orders by `totalCount` are on the response and stay class B.

The earlier oracle holes I re-read are closed: every data key (`compare` `:459`), the full refusal envelope (`:295`), tie runs (`:344`), end cursors (`:335`), a failed digest voids the run (`eck/corpus/tools/groupby-verdict.mjs:192`), a class A case whose live answer reads rows is digested (`:214`), and any case not run fails the exit (`:245`).

## Q5
The recorded Opportunities and Tasks documents are must-serve, and the fe.02 variables carry no `viewId`. What is still missing for the stock boards is stage 3 in the browser. The brief says that run has not happened since stage 1, which was before 2a–2c: the next window of a column, a sort by a text field, a drag, and a second session after it asks again (`eck/docs/wp/WP-070-group-by.md:145` and `:264`). A second full verification of the merged tree after 2c was also not run. The calendar is outside the claim (decision 12).

## Verdict
HOLD. The serve-or-refuse structure matches the decisions I read, and I found no demonstrated wrong board value. The oracle can still call a wrong group order equal, and the browser stage has not been run on this tree.

## Requested checks
RC1. Working directory: repository root. Permission: read-only. Budget: under a minute. Run `node --input-type=module -e "import { classify, compare } from './eck/corpus/tools/groupby-compare.mjs'; import fs from 'node:fs'; const rec = JSON.parse(fs.readFileSync('eck/contract/v2.59.3/group-by/order/order.opp.agg.sum.asc.json','utf8')); const how = classify(rec); const reversed = structuredClone(rec.response); reversed.body.data.opportunitiesGroupBy.reverse(); console.log(how.class, how.why, compare(rec.response, reversed, how).outcome);"`. Observation that settles finding 1: the printed outcome is `equal`.

RC2. Working directory: repository root. Permission: read-only. Budget: one date query against the reference and the gateway. Replay `dates.tz.01` (Europe/Berlin, DAY) and one instant within an hour of local midnight in a zone listed as accepted and not unstable. Observation: the group value matches the reference. A mismatch settles finding 2 for that zone.

---

### Findings

- **F18-1** [blocker] `eck/corpus/tools/groupby-compare.mjs:197`, `eck/corpus/tools/groupby-compare.mjs:212`, `eck/corpus/tools/groupby-compare.mjs:417`, `eck/contract/v2.59.3/group-by/order/order.opp.agg.sum.asc.json:23`, `eck/contract/v2.59.3/group-by/twin-cases.json:4222` - The twin treats an orderBy key that the response does not contain as a tie, so a wrong group order compares equal. order.opp.agg.sum.asc orders five stage groups by sumAmountAmountMicros and selects only totalCount and groupByDimensionValues. groupKeyValue returns undefined, tiesOf marks every neighbour tied, the pinned class is C, and compareGroups pairs the groups as a set. Invariant 6 (the twin cannot call a wrong answer equal) is false for that served case. Reversing the five groups leaves the set of dimension values and counts unchanged. Trigger: A group-by orders by an aggregate that is not selected, returns every group (limit 100, five stages), and the engine emits those groups in a different order. Evidence: read-code: groupKeyValue reads aggregate path[1] only when the group object has that property; tiesOf marks a pair tied when no key yields two defined differing values.; read-code: The query selects totalCount and groupByDimensionValues only, with orderBy aggregate sumAmountAmountMicros and limit 100. The recorded order is CUSTOMER, SCREENING, NEW, PROPOSAL, MEETING, which is not totalCount order.; read-code: The case is class C with why "orderBy leaves neighbouring groups tied; no edges".; read-code: A fully tied group run is paired by groupByDimensionValues and compared as a set. Verify: RC1: classify the recording and compare it with the same body after reversing opportunitiesGroupBy. The outcome equal confirms the hole. Remedy: When an order key is absent from the response, compare that case as unordered only after refusing it, or carry the order values into the comparison (a side channel on the twin, or a test that asserts the engine order against the recording's group sequence). Do not count the case equal on a set comparison.
- **F18-2** [major] `eck/corpus/tools/probe-groupby-zones.mjs:75`, `eck/crates/crm-exec/src/zones.rs:74`, `eck/docs/notes/group-by.md:568` - A zone is served when the 2025b file's 2021 transition signature matches its own 2026, 2028 and 2030 signatures. That does not compare the offsets with tzdata 2022a. A historical correction already folded into the 2025b file, or a transition those three years do not show, is marked stable, looked up in the 2025b data, and can produce a wrong DAY/WEEK/MONTH/QUARTER/YEAR bucket. Trigger: A DATE_TIME grouped by DAY..YEAR in a named zone that the file lists as accepted and not unstable, at an instant whose 2022a offset differs from the 2025b offset. Evidence: read-code: stable() compares yearSig(2021) with 2026, 2028 and 2030, plus 1 January and 1 July offsets, all read from tail_tz.json (ICU 2025b).; read-code: A name in accepted and not in unstable is served through resolve_zone of that same data.; read-code: The stage 2b account leaves open a rule change the test of the data cannot see, and says the live twin had no summer instants in the zones that changed. Verify: RC2: replay a Berlin DAY recording and one near-midnight instant in a zone the file marks stable, against the reference. A differing group value confirms a wrong bucket. Remedy: Diff the served zones against the 2022a tz database for the years the imported rows actually occupy, and add any zone that differs to unstable so the executor refuses it by name.

### Prior findings

- F02-1 - fixed - One projection read of the object table; grouping and the window are in Rust (crm-exec/src/group_by.rs:346-356).
- F02-2 - fixed - A cut with no total order, or a tie across the boundary, is group-by (cut) (crm-core/src/group_by.rs:1204 and :1268).
- F02-3 - fixed - Decision 2 allows a capacity refusal after an authorized read; validation and permission still return before Store::read.
- F02-4 - fixed - There is no per-group statement. The page is sliced in Rust from the one read.
- F02-5 - fixed - offset_of and window implement the recorded rank window, including -1 as nine records (group_by.rs:819 and :1406).
- F02-6 - fixed - pageInfo without a node plan does not load records, so the cursors are those of an empty page.
- F02-7 - fixed - {amount:true} and {owner:true} are named refusals; includeRecords is argument_not_allowed; explicit unnest is refused.
- F02-8 - fixed - group_access is OpKind::Aggregate with edges; order keys are compiled only when edges are selected; a validation answer skips decide.
- F02-9 - fixed - The twin digests row columns before and after, and a moved digest voids an equal case.
- F02-10 - fixed - Text orderByForRecords uses crm-collate in rank_key. The variable-driven board order is classified from resolved arguments.
- F02-11 - still-open - Decision 12 descope the calendar, and there is still no recorded calendar document (WP-070-group-by.md:275).
- F02-12 - fixed - Stage 3 is an explicit second ask. Live refetch stays out of scope.
- F02-13 - fixed - Classes A-D are all counted, and a frontend refusal or a case not run fails judge.
- F03-1 - fixed - Same one-read fix as F02-1. Relation reads remain the list loader, as decision 2 states.
- F03-2 - fixed - A null stored list is refused by name (dimension.rs:189), so empty and null are not answered as one value.
- F03-3 - fixed - sum and avg accumulate i128 and convert once; a non-integer or a magnitude at 2^53 is refused (metrics.rs:201).
- F03-4 - fixed - Record ids are not bound in per-group IN lists.
- F03-5 - fixed - The 24 frontend rows are class C or B, and unordered groups are compared as sets that include counts and aggregates.
- F03-6 - fixed - A definition object that contains unnest does not take the nested-subfields success path (group_by.rs:565).
- F03-7 - fixed - Zone spelling is the probed list, exact case, before any bucket arithmetic (zones.rs:67, date.rs:329).
- F03-8 - fixed - Freshness is the column digest, not aggregate totals.
- F03-9 - still-open - The calendar document is still unrecorded and the browser stage has not been run since stage 1.
- F04-1 - fixed - Acceptance is no longer byte-for-byte for the frontend. Unordered groups compare as sets.
- F04-2 - fixed - A class C group is paired by dimension and then compared field by field, including aggregates. Sum uses exact integers. The remaining blind spot is an unselected order key, filed as finding 1.
- F04-3 - fixed - The object rows come from one read. A join-column contradiction retries once and then refuses.
- F04-4 - fixed - START is not passed a raw offset. The window is computed in Rust.
- F04-5 - fixed - Rule 19 sentences come from the data file. includeRecords is not a declared argument. edges{nope} stays a named refusal of the server fault.
- F04-6 - fixed - A bigint dimension that is not an exact integer below 2^53 is refused (dimension.rs:206).
- F04-7 - still-open - Text record order is now ranked in Rust. A non-null viewId UUID is still refused (group_by.rs:873). The recorded board variables do not send viewId. A board with more groups than limit and no orderBy is still a cut refusal.
- F04-8 - fixed - The second session is specified as a fresh ask, not as the live-updates stream.
- F04-9 - fixed - offset_at errors outside the port window and the executor refuses that by name.
- F04-10 - fixed - A relation sub-field is refused by name. The join column is served only for an active many-to-one, with a target read check.
- F04-11 - fixed - A multi-select option that is not a bare word is refused (dimension.rs:223).
- F05-1 - fixed - limits.none and records.noorder style cuts are refused by name instead of substituting an engine order.
- F05-2 - fixed - The projection and the record page come from the same read.
- F05-3 - fixed - Of-the and DATE buckets take no zone. addressLat is not a served part. Numeric strings are not passed through the list formatter.
- F05-4 - fixed - Composite and relation booleans are refused. group_access sets OpKind::Aggregate even with edges (access.rs:327).
- F07-1 - fixed - Only a neighbouring tied run is reordered. Positions outside the run stay in order (groupby-compare.mjs:344).
- F07-2 - fixed - A digest that is missing or not ok makes the run void (groupby-verdict.mjs:192).
- F07-3 - fixed - A frontend case that is not equal, and any selected case not run, fails judge (groupby-verdict.mjs:245-248).
- F07-4 - fixed - A group-by beside a validation root is refused before any store call (lib.rs:361).
- F07-5 - fixed - contradicts() retries once when a selected relation's target is no longer live (crm-exec/src/group_by.rs:130).
- F07-6 - still-open - whole_below_2_53 accepts a stored safe integer. A currency amount the import already rounded into that range is still summed (metrics.rs:231).
- F07-7 - fixed - refusalByName requires HTTP 200, one eck_unsupported error, a non-empty reason, and data null (groupby-compare.mjs:295).
- F07-8 - fixed - startCursor and endCursor are rewritten only when they are the first and last edges (groupby-compare.mjs:335).
- F07-9 - still-open - The 64 MiB check runs after store.read has returned the whole projected array (crm-exec/src/group_by.rs:357-378).
- F07-10 - fixed - require_target_readable asks a Read of the target object before the liveness query (access.rs:341).
- F07-11 - fixed - An inactive relation or a morph join column is refused (group_by.rs:618).
- F08-1 - fixed - compare walks every key of data (groupby-compare.mjs:459).
- F08-2 - fixed - judge fails a frontend refusal and a missing credential (groupby-verdict.mjs:246-248).
- F08-3 - still-open - The read is now a key projection (crm-exec/src/group_by.rs:91). The byte check is still after the store returns that array (:357).
- F08-4 - fixed - digestOf hashes every scalar column, and objectsOfCase derives the objects from the case.
- F09-1 - fixed - A frontend eck_unsupported is outcome refused, and judge requires frontend outcome equal.
- F09-2 - fixed - A selected relation whose target disappears between the reads is a contradiction and is retried, then refused.
- F09-3 - fixed - A second array root is passed to compareGroups.
- F09-4 - fixed - A different case stays different when its digest moves; only an equal case becomes void (groupby-verdict.mjs:225).
- F09-5 - fixed - The specification now limits invariant 1 to the grouped rows. A node relation still uses the list loader, including a self relation.
- F09-6 - still-open - Same as F07-6: a micros value rounded into the safe-integer range is summed.
- F09-7 - fixed - plan_group_connection uses a lenient place, so an unknown node or pageInfo field is Null (select.rs:402 and :499).
- F12-1 - fixed - depends() digests a recorded class A case when its live class is not A (groupby-verdict.mjs:214).
- F12-2 - fixed - Any selected not-run case is a failure, frontend or not (groupby-verdict.mjs:245).
- F14-1 - fixed - objectsOfCase walks groupBy, filter, orderBy and orderByForRecords after resolving variables (groupby-verdict.mjs:74-106). A parse error is objectsError and voids a row-reading case.

## Verdict: HOLD

The serve-or-refuse path matches the decisions I read and I found no demonstrated wrong board value, but the twin still calls a wrong group order equal when the order key is an unselected aggregate, and the stage 3 browser run has not been done on this tree.

### Blockers

- **F18-1** `eck/corpus/tools/groupby-compare.mjs:197`, `eck/corpus/tools/groupby-compare.mjs:212`, `eck/corpus/tools/groupby-compare.mjs:417`, `eck/contract/v2.59.3/group-by/order/order.opp.agg.sum.asc.json:23`, `eck/contract/v2.59.3/group-by/twin-cases.json:4222` - The twin treats an orderBy key that the response does not contain as a tie, so a wrong group order compares equal. order.opp.agg.sum.asc orders five stage groups by sumAmountAmountMicros and selects only totalCount and groupByDimensionValues. groupKeyValue returns undefined, tiesOf marks every neighbour tied, the pinned class is C, and compareGroups pairs the groups as a set. Invariant 6 (the twin cannot call a wrong answer equal) is false for that served case. Reversing the five groups leaves the set of dimension values and counts unchanged. Verify: RC1: classify the recording and compare it with the same body after reversing opportunitiesGroupBy. The outcome equal confirms the hole. Remedy: When an order key is absent from the response, compare that case as unordered only after refusing it, or carry the order values into the comparison (a side channel on the twin, or a test that asserts the engine order against the recording's group sequence). Do not count the case equal on a set comparison.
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
- **F07-6** (prior, still-open) `eck/crates/crm-core/src/group_by.rs:865` - The integer sum gate proves exact arithmetic for the encountered local prefixes only. This leaves a reference-order risk for NUMBER and an independent provenance risk for amountMicros imported through a rounded number.
- **F07-7** (prior, fixed) `eck/corpus/tools/groupby-compare.mjs:275` - The oracle can classify a malformed or partially successful response as a valid named refusal before checking HTTP status or the refusal envelope.
- **F08-1** (prior, fixed) `eck/corpus/tools/groupby-compare.mjs:218` - A successful multi-root response whose first root is an array is classified and compared only through its first data value; a wrong later group-by root can be reported equal.
- **F08-2** (prior, fixed) `eck/corpus/tools/groupby-twin.mjs:227` - The twin can exit zero when mandatory frontend cases are refused or not run, so a successful process does not enforce the specification's must-serve requirement.
- **F09-1** (prior, fixed) `eck/corpus/tools/groupby-twin.mjs:271` - The twin exits 0 when every mismatch is an eck_unsupported refusal, so refusing the 24 must-serve frontend cases does not fail the run that stage 2 will treat as the proof.
- **F09-2** (prior, fixed) `eck/crates/crm-core/src/select.rs:1103` - Grouping by a join column and selecting that relation can show an edge whose own join key was nulled from a later target read, while groupByDimensionValues still holds the id from the object snapshot.
- **F12-1** (prior, fixed) `eck/corpus/tools/groupby-twin.mjs:201` - A case recorded as class A receives no dependency digest even when its live reference answer has become a successful row-reading answer. If ours equals that live answer, the case remains equal despite movement, and recording drift is only reported, so the twin can certify an answer without the required before/after dependency evidence.
- **F17-1** (prior, not-checked) `eck/collab/wp-070/handoffs/15-fable-acceptance.md:58` - The package does not meet its own acceptance criteria because the browser stage and a second complete verification of the merged tree after stage 2c have not run.

### Unproven scenarios

- The live-twin totals (519 equal, 0 different, 24 frontend equal) and the store-call net (0 wrong) are the stage notes. No report file was in the tree, and those commands were not re-run.
- Zone offsets were not compared with a tzdata 2022a database. Finding 2 is the method, not a demonstrated wrong bucket.
- Whether any imported amountMicros was rounded into ±2^53 and then summed in a served group.
- NUMBER values that are distinct integers and the same f64, through bucket_key (crm-core/src/group_by.rs:1160).
- The stage 3 browser: column scroll, a text sort, a drag, and a second session after it asks again.
- A second full test run of the merged tree after stage 2c.

### First-run checklist (observable)

- [ ] The twin stdout shows different 0, drifted 0, credential failures 0, not run 0, run void: no, frontend 24 equal, the class tally summing to 763, and no FAILED line, before an exit code 0 is believed.
- [ ] order.opp.agg.sum.asc printing equal is a set comparison. Exit 0 does not show that the groups are in the reference sum order (CUSTOMER, SCREENING, NEW, PROPOSAL, MEETING). That sequence has to be checked on its own before the order is believed.
- [ ] The store-call net prints 0 wrong.
- [ ] On the Opportunities board, five stage columns show cards; after a drag the card's column matches its stage; a second session shows that column after it asks again.
- [ ] A DAY bucket of a DATE_TIME in Europe/Berlin near local midnight matches the reference group value in the response body.
