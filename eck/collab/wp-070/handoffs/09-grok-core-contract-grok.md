# Handoff 09 - Grok (grok): core-contract-grok

Date: 2026-11-24 10:01 local. Author: Grok (grok) (model grok-4.7, effort high), grok-cli 1.0.77.
Reviewer: grok :: grok-4.7 [grok] (provider from roster, model from roster; engine grok (C:\Users\Dmytro\.grok\bin\grok.exe); provider fingerprint 8c4f8ce6de16; harness grok-cli 1.0.77).
Preflight: ok: signed in (usable reply 0 min ago).
Effort: high sent (requested xhigh, mapping grok-v1, by caps-v1: engine:grok, any model; not confirmed by the provider). Consultation id: ec487fbe-67cc-4a29-92c9-f9a3beeed8cc.
Invocation: `codex-consult.ps1` (mode: new, sandbox: read-only, purpose: core-contract). Argv: `grok --prompt-file C:\Users\Dmytro\AppData\Local\Temp\codex-consult-prompt-168a29f90ca74636b4b17c8d850f0575.txt --output-format streaming-json -m grok-4.7 --reasoning-effort high --disable-web-search --tools read_file,list_dir,grep --disallowed-tools use_tool,search_tool,write,run_terminal_command --permission-mode dontAsk --no-subagents` (prompt from a file: --prompt-file).
Parent thread: (none - new thread). Result thread: `01a20cb9-2c7a-72b3-807a-47427e98170d` (source: events).
Brief: `eck/collab/wp-070/handoffs/06-fable-core-contract.md` (sha256 f3b9e0c3fba3). Reviewed: a8d985f49a, base a8d985f49a9bb6109d9cd3ca56b3fcb8055ea0bd, tree sha256 8b8135a57083, 0 changed files.
Bridge outcome: usable reply. Wall time: 1069.4 s. Tokens: in 252139 (cached 1653248), out 62488, reasoning 53509.
Engine turns: 1 (each one a SuperGrok subscription prompt).
Warnings: routing: no lab known for #16 grok :: grok-4.7 [grok] (its model id has no known vendor prefix) - it counts as a lab of its own; give its roster entry a "lab".
Timeout: 2400 s (the default of purpose core-contract); continuation after a timeout kill: up to 900 s.
Verdict: ADVISE - Stage 1's plan, one object read and named refusals are a sound base, but a join-column answer can contradict itself and the twin can pass a must-serve refusal. Findings: 2 blocker, 4 major, 1 minor, 0 note (F09-1..F09-7, tracked in `findings.json`). Structured reply (prompt-only transport): `handoffs/09-grok-core-contract-grok.reply.json`.
Raw event stream: `handoffs/09-grok-core-contract-grok.events.jsonl`.
Verbatim reply follows.

---

## Verdict

**BUILD ON IT AFTER FIXES.** The split between `plan`, one object read, named refusals and `OpKind::Aggregate` before the store is sound. Before dates or more aggregates: make a must-serve refusal fail the twin, stop rewriting a grouped join key from a later read, and do not read the object table again for a self-relation.

Not read, because the shell is disabled or the brief does not include them: `git diff`, the assertions in `store_calls.rs`, `group-by-rules.json`, `derive-groupby-rules.mjs`, and the observation past the limit and aggregate sections. The merged-tree rerun is not in the brief.

## Q1

The object table is read once: `SELECT data ... LIMIT $crm_group_cap` (`eck/crates/crm-exec/src/group_by.rs:167-171`). Counts, sums and the window use that vector (`:199-220`).

Not set aside: `check_targets` (`:263-282`) plus a selected relation lets `shape_node_at` null the node's join key (`eck/crates/crm-core/src/select.rs:1103-1120`) while the group id stays the first read (`eck/crates/crm-core/src/group_by.rs:809-820`). A self-relation dimension is refused (`:479-484`); a selected self-relation is read again in `load_level` (`eck/crates/crm-exec/src/lib.rs:1168-1230`). Other tables follow the list. The barrier test does not cover either hole.

## Q2

No undecided cut is served. Group `orderBy` is `group-order` (`group_by.rs:682-686`). Too many groups is `cut` (`:834-842`). `limit` absent, null, 0, negative or not whole becomes 50; a positive integer is kept (`:507-525`). Offset null is 0, `-1` yields 9 rows, `1.5` becomes 1, below `-1` is refused, and `2147483647`/`2147483648` yield none (`:540-552`, `:1007-1011`). A group that fills the window exactly is served (`:1017-1019`). A tie of the client keys at an edge is `cut` (`:1025-1031`). The id tie-break does not allow it. Other positive floats truncate like the recorded `1.5`.

## Q3

Served dimensions are SELECT `true` and `<name>Id: true` (`:438-500`). `{amount:true}`, relations, dates, text and `unnest` are refused (`:451-467`). A bare object is accepted (`:384-390`), which is the board's shape. Defaults are applied in `args.rs:12-36`. Aliases and fragments are `selection` (`:254-270`). Two recorded refusals are `validation-order` (`:703-708`). Unknown names at the group root are null (`tests.rs:305-310`). Unknown `node` and `pageInfo` fields are refused (`select.rs:425-429`, `:458-461`), stricter than decision 6's null. That refuses; it does not invent an answer.

## Q4

`decide` runs before `Store::read` (`lib.rs:357-368`). Validation answers do not (`:267-274`, exec `group_by.rs:153-159`). `group_access` is `Aggregate` with or without edges (`access.rs:329-331`) and names the grouped key, sums, node fields, node relations (`:204-210`) and client order keys only with edges (`:308-328`). The id tie-break is ordered, not omitted. `deletedAt` in the soft-delete clause is unlisted (`filter.rs:106-120`), as on the list path. Target `id` and `deletedAt` are `pointed_at` with an empty field list (`access.rs:338-343`).

## Q5

Null and absent are skipped; an all-null group is null; the total is `i128` then one integer (`group_by.rs:865-924`). Past ±2^53, fractions and non-numbers are `value` (`:899-917`). A wrong sum is still possible: `amountMicros` is stored as the API's JSON number (`empty_text.rs:3-8`, `document.rs:301`), so a pre-rounded safe integer is accepted and can disagree with `numeric`. Fractions are refused, not guessed. The live board sums matched; a huge-micros row was not checked.

## Q6

Served answers compare dimension values, `totalCount`, aggregates and records (`groupby-compare.mjs:301-316`). A class D cursor matches if it is any cursor on that page (`:292-296`).

A refusal is not a difference (`:330-331`), and the exit code ignores refusals (`groupby-twin.mjs:271`), so dropping the 24 frontend cases still exits 0. Only the first root value is compared (`groupby-compare.mjs:218`, `:338-344`). `different` becomes `void` when a digest moves (`groupby-twin.mjs:254`). A failed digest keeps ids only, or a stable error (`:191-192`). Credential failures are `not run` (`:227`).

## Q7

`GroupByPlan` cannot grow in place: one string key, no group order (`group_by.rs:166-179`), string `BTreeMap` (`:826`), `position` only (`:634-641`), number/uuid compare only (`:939-951`). Add a list of typed dimension values and group-order terms first, and refuse any cut that is not total at the boundary. Keep one object read; join sub-fields in that statement. Spell-check zones before `tail_zoned`. Refuse currency sums that are not safe integers.

Build the plan type and the twin fixes first, then dates, then aggregates and group order.

## Requested checks

RC1: In `eck/crates/crm-exec/tests/group_by.rs`, arm the barrier to soft-delete the company after the object read of a `companyId` group-by that selects `companyId` and `company`. Directory: repository root. Permission: workspace-write. Observation: edge `companyId` against `groupByDimensionValues` (finding #2). Budget: one test, under one minute.

---

### Findings

- **F09-1** [blocker] `eck/corpus/tools/groupby-twin.mjs:271`, `eck/corpus/tools/groupby-compare.mjs:330` - The twin exits 0 when every mismatch is an eck_unsupported refusal, so refusing the 24 must-serve frontend cases does not fail the run that stage 2 will treat as the proof. Trigger: A regression turns OpportunitiesGroupByRecords or OpportunitiesGroupByAggregates into group-by (dimension) or another named refusal while every other case is equal or refused. Evidence: read-code: If errors[0].extensions.code is eck_unsupported, compare returns outcome refused and an empty difference list, without reading data.; read-code: process.exitCode is set from different.length and moved digests only. frontend.refused is printed and does not affect the exit code. Verify: Call compare on a frontend recording whose actual body is a single eck_unsupported error and confirm the twin's exit expression stays 0 when that is the only non-equal outcome. Remedy: Exit non-zero when a case on the must-serve list is refused, and keep that list beside the different tally.
- **F09-2** [blocker] `eck/crates/crm-core/src/select.rs:1103`, `eck/crates/crm-exec/src/group_by.rs:234`, `eck/crates/crm-core/src/group_by.rs:809` - Grouping by a join column and selecting that relation can show an edge whose own join key was nulled from a later target read, while groupByDimensionValues still holds the id from the object snapshot. Trigger: A group-by on companyId or ownerId selects that relation, and the target is soft-deleted after the object read and after check_targets, before load_around. Evidence: read-code: The object rows are grouped first; check_targets and load_around are later Store::read calls. The group value is taken from the first Data.; read-code: If the loaded to-one target is soft-deleted, the parent's selected join key is written as JSON null.; read-code: The barrier test moves stage and renames a company. It does not group by the join column while selecting the relation. Verify: Run RC1 and compare the edge's companyId with groupByDimensionValues after the barrier delete. Remedy: Shape the grouped join key from the object snapshot. Do not null it from a target read that happened later. Keep the nested relation as the list does.
- **F09-3** [major] `eck/corpus/tools/groupby-compare.mjs:218`, `eck/corpus/tools/groupby-compare.mjs:338` - When data has more than one root and both values are arrays, compare checks only the first value, so a wrong second group-by is equal if the first matches. Trigger: One operation selects two GroupBy roots, the first answer matches, and the second differs in counts, aggregates or edges. Evidence: read-code: rootValue returns Object.values(data)[0].; read-code: listAnswer requires the data keys to match, then group comparison uses only those two first values. Verify: Feed compare two bodies whose data keys match and whose second arrays differ, and confirm outcome equal. Remedy: Compare every data key. If more than one root is present, compare the whole body.
- **F09-4** [major] `eck/corpus/tools/groupby-twin.mjs:191`, `eck/corpus/tools/groupby-twin.mjs:254` - A real difference is removed from the different list when a digest moves, and a digest that errors or falls back to ids can stay stable while grouped fields change. Trigger: The reference changes a grouped field during the run, or the digest query cannot read updatedAt, while our answer disagrees with the live reference. Evidence: read-code: The digest selects id, updatedAt and deletedAt. On an error at page 0 it retries with id only; a later error returns {plural, error} with no hash.; read-code: If the object's digest moved, or any relation object moved and the query text contains edges, outcome is replaced with void. Verify: Replay a fixture where compare returns different and the digest result is {error}, and confirm the case is not void and not in different. Then repeat with a moved digest and confirm different loses the case. Remedy: Keep outcome different when both void and different apply. If the digest query fails or truncates, mark the run void rather than unchanged.
- **F09-5** [major] `eck/crates/crm-core/src/group_by.rs:479`, `eck/crates/crm-exec/src/lib.rs:1168` - Invariant 1 forbids a second read of the object table, but only a self-relation used as the dimension is refused. Selecting that relation on the node reads the same table again in a later transaction. Trigger: groupBy is a SELECT or a foreign key of another object, and the node selects a to-one or to-many whose target id is the grouped object. Evidence: read-code: A join column whose target id equals the object id is refused because the target check would read the table twice.; read-code: guard_node allows a served relation target with no same-table check.; read-code: load_level batch-reads each relation target, including a target equal to the parent object, in a second Store::read. Verify: Plan a group-by whose node selects a self to-one, count Store::read calls against the object table, and confirm two. Remedy: Refuse a node relation whose target is the grouped object, the same way the self-relation dimension is refused, until it is part of the one statement.
- **F09-6** [major] `eck/crates/crm-core/src/group_by.rs:899`, `eck/crates/crm-core/src/document.rs:301`, `eck/crates/crm-import/src/empty_text.rs:3` - sum accepts a stored amountMicros that is already a safe JSON integer. The importer keeps the public API's JSON number, so a micros rounded into ±2^53 is served and can disagree with the reference numeric sum. Trigger: Group an opportunity or eckProbe whose raw |amountMicros| is greater than 2^53 but whose imported JSON number is an integer inside that range, and select sumAmountAmountMicros. Evidence: read-code: sum adds i64, u64 or an f64 that has fract 0 and abs at most 2^53, then emits one JSON integer. It never sees the original numeric.; read-code: amountMicros is PartKind::Number: a JSON number is kept and a string is rejected.; read-code: The importer reads records through the public API only. Verify: Import one row whose PostgreSQL amountMicros is not a safe integer, then compare sumAmountAmountMicros with the reference for that single group. Remedy: Refuse a currency sum unless every stored amountMicros is a safe integer that was not produced by an f64 round trip, or store the raw decimal before serving that sum. Supersedes: F04-6.
- **F09-7** [minor] `eck/crates/crm-core/src/select.rs:425`, `eck/crates/crm-core/src/select.rs:458`, `eck/docs/wp/WP-070-group-by.md:86` - Decision 6 says an unknown field in a node or in pageInfo is null. The list planner refuses those fields, and group-by wraps that as group-by (selection), so a settled lenient answer is refused by name. Trigger: A group-by selects pageInfo { nope } or edges { node { nope } } on an otherwise served SELECT dimension. Evidence: read-code: Decision 6: an unknown field at the group root, in a node or in pageInfo is null; edges { unknown } is the recorded failure.; read-code: An unknown edge field and an unknown pageInfo field return Err. The node-field test expects nope to refuse.; read-code: plan_connection errors are wrapped as group-by (selection). Verify: Replay the recorded pageInfo-unknown and node-unknown documents and compare the envelope with null versus eck_unsupported. Remedy: When stage 2 serves decision 6, map those two planner errors to null. Leave edges without node, and edges { nope }, as refusals until the recorded failure is in the data file.

### Prior findings

- F02-1 - fixed - Object rows, counts and sums come from one read. Relation rows of another table remain a later read by decision 2. The join-key nulling is a new claim.
- F02-2 - fixed - A group count above limit is group-by (cut). The engine does not keep a raw-value prefix.
- F02-3 - fixed - The 50,000-row overflow is a capacity refusal after an allowed read. Validation still returns before the store.
- F02-4 - still-open - Per-group SQL scans are gone and the row cap is 50,000, but the 64MiB check runs only after those rows are buffered (exec group_by.rs:182-197).
- F02-5 - fixed - The rank window is applied in Rust. Tests cover -1, 1.5, null and 2147483648.
- F02-6 - fixed - pageInfo without edges has no node plan, so the page rows are empty and both cursors are null.
- F02-7 - fixed - plan, not the port, is the gate. {amount:true} is refused; the board's single object is accepted.
- F02-8 - fixed - Order keys are named only when edges are selected. A non-position order is records-order, and an order without edges is not evaluated.
- F02-9 - fixed - The twin digest is id, updatedAt and deletedAt, not aggregate totals. The error fallback is a new claim.
- F02-10 - still-open - A text orderByForRecords is still group-by (records-order). Variable position order is classified as decided. Stage 3 still requires the text gesture.
- F02-11 - fixed - Decision 12 takes the calendar out of this package.
- F02-12 - fixed - Stage 3 now says the second session shows the card after it asks again. Live refetch stays out of scope.
- F02-13 - fixed - Acceptance counts classes A-D and says the must-serve lists must be served. The twin exit code does not enforce that yet.
- F03-1 - fixed - There is no second id-list read of the object for nodes. The remaining cross-snapshot case is the join-key nulling.
- F03-2 - fixed - Stage 1 does not group or aggregate arrays. Decision 7 refuses a result that depends on empty versus null.
- F03-3 - fixed - Served sums use i128 and one final integer. Non-integers and sums past 2^53 are refused.
- F03-4 - fixed - Stage 1 does not bind per-group id lists. One SELECT data reads the object.
- F03-5 - fixed - The 24 frontend replays are 16 class C and 8 class B, compared as a set of groups with exact records, not byte for byte.
- F03-6 - fixed - An explicit unnest on a SELECT is group-by (dimension).
- F03-7 - fixed - Every date dimension is refused before tail_zoned. Stage 2 still must spell-check the zone first.
- F03-8 - fixed - Freshness is no longer a totals comparison. See the digest fallback finding for the remaining hole.
- F03-9 - fixed - The calendar is out of scope and is not an acceptance objective of this package.
- F04-1 - fixed - Acceptance no longer requires the 24 frontend bodies byte for byte. Class C compares a set of whole groups.
- F04-2 - fixed - Class C groupDifferences includes totalCount and every aggregate. Served sums are i128, not naive f64.
- F04-3 - fixed - Record edges are the same Data as the projection. The old second WHERE id IN read is gone.
- F04-4 - fixed - offsetForRecords is not passed to SurrealQL START. The window matches rule 21 for the recorded values.
- F04-5 - fixed - The serving gate is plan. Unknown edge fields are refused by the list planner. includeRecords is an unknown argument. Non-position order is not turned into FORBIDDEN.
- F04-6 - still-open - Currency dimensions are not served and values past 2^53 are refused, but a pre-rounded safe JSON number is still summed. Replaced by the new sum finding.
- F04-7 - still-open - Text orderByForRecords is still refused, which stage 3 requires for a board sorted by name. The 200-group cap is gone and the calendar is out of scope.
- F04-8 - fixed - The spec no longer requires the live-refetch path for the second session. That session must ask again.
- F04-9 - fixed - DATE and DATE_TIME dimensions are refused, so tail_zoned's 1970-2100 RangeError is not reached.
- F04-10 - fixed - Relation sub-fields are group-by (relation). Stage 2 has to join them inside the one statement.
- F04-11 - fixed - MULTI_SELECT is not a served dimension. Decision 7 refuses a non-bare option rather than guessing the array literal.
- F05-1 - fixed - limits.none and records.noorder.1 are refused as cut instead of being served as an engine-ordered subset.
- F05-2 - fixed - The projection and the record page are not two reads of the object. Id lists are chosen in memory from the first result.
- F05-3 - fixed - Served dimension values are the stored SELECT text or join id. Dates, arrays, currency dimensions and numeric-string formatting are not on this path.
- F05-4 - fixed - plan refuses {amount:true} and {owner:true}. group_access sets OpKind::Aggregate even when edges are selected.

## Verdict: ADVISE

Stage 1's plan, one object read and named refusals are a sound base, but a join-column answer can contradict itself and the twin can pass a must-serve refusal.

### Blockers

- **F09-1** `eck/corpus/tools/groupby-twin.mjs:271`, `eck/corpus/tools/groupby-compare.mjs:330` - The twin exits 0 when every mismatch is an eck_unsupported refusal, so refusing the 24 must-serve frontend cases does not fail the run that stage 2 will treat as the proof. Verify: Call compare on a frontend recording whose actual body is a single eck_unsupported error and confirm the twin's exit expression stays 0 when that is the only non-equal outcome. Remedy: Exit non-zero when a case on the must-serve list is refused, and keep that list beside the different tally.
- **F09-2** `eck/crates/crm-core/src/select.rs:1103`, `eck/crates/crm-exec/src/group_by.rs:234`, `eck/crates/crm-core/src/group_by.rs:809` - Grouping by a join column and selecting that relation can show an edge whose own join key was nulled from a later target read, while groupByDimensionValues still holds the id from the object snapshot. Verify: Run RC1 and compare the edge's companyId with groupByDimensionValues after the barrier delete. Remedy: Shape the grouped join key from the object snapshot. Do not null it from a target read that happened later. Keep the nested relation as the list does.
- **F02-1** (prior, fixed) `eck/docs/wp/WP-070-group-by.md:53` - Separate transactions for group membership, record hydration and relations can return a response that combines incompatible row versions.
- **F02-2** (prior, fixed) `eck/docs/wp/WP-070-group-by.md:72` - Sorting groups by raw value before an unordered cut can change the returned group membership, and an aggregate tie crossing a cut creates the same problem.
- **F02-3** (prior, fixed) `eck/docs/wp/WP-070-group-by.md:47` - The proposed projection overflow refusal requires a table read, which conflicts with the fixed zero-table refusal invariant.
- **F03-1** (prior, fixed) `eck/docs/wp/WP-070-group-by.md:45` - The projection and node reads can combine groups and aggregates from one store state with nodes from another, producing an answer that never represented one request snapshot.
- **F03-2** (prior, fixed) `eck/docs/wp/WP-070-group-by.md:69` - The canonical store loses empty-versus-null information required by some recorded array aggregates, so Decision 6 cannot always compute the reference answer from its projection.
- **F05-1** (prior, fixed) `eck/docs/wp/WP-070-group-by.md:72` - Decisions 7 and 3 substitute an engine order for an order the recordings call undefined, then cut. The resulting proper subset is a different answer: limits.none is class C and keeps 50 of 599 company-name groups, limits.people.email.default is class C and keeps 50 of 1,200 groups, and records.noorder.1 is class D and keeps an unordered page of 10 records. Set comparison does not make that subset contract-free.
- **F07-1** (prior, not-checked) `eck/corpus/tools/groupby-compare.mjs:205` - A tie discards enforceable ordering constraints. One tied pair makes every group's edges unordered, and one tied group pair makes the entire group list unordered.
- **F07-2** (prior, not-checked) `eck/docs/wp/WP-070-group-by.md:128` - Equal pre- and post-run digest objects can represent failed, incomplete or weak reads. The twin also leaves the imported side outside its digest check.
- **F07-3** (prior, not-checked) `eck/docs/wp/WP-070-group-by.md:133` - The twin can exit successfully with required frontend cases refused or unrun. Its credential check also misses HTTP auth failures outside two GraphQL error strings.
- **F07-4** (prior, not-checked) `eck/crates/crm-core/src/classify.rs:221` - The gateway executes distinct roots together while the success comparator checks only the first root. A recorded validation error in one root can also be combined with another root's record read and response.
- **F07-5** (prior, not-checked) `eck/crates/crm-exec/src/group_by.rs:205` - A foreign-key group can expose its target ID while an edge's selected scalar key is null, because target validation and relation-based node shaping use separate reads.
- **F07-6** (prior, not-checked) `eck/crates/crm-core/src/group_by.rs:865` - The integer sum gate proves exact arithmetic for the encountered local prefixes only. This leaves a reference-order risk for NUMBER and an independent provenance risk for amountMicros imported through a rounded number.
- **F07-7** (prior, not-checked) `eck/corpus/tools/groupby-compare.mjs:275` - The oracle can classify a malformed or partially successful response as a valid named refusal before checking HTTP status or the refusal envelope.
- **F08-1** (prior, not-checked) `eck/corpus/tools/groupby-compare.mjs:218` - A successful multi-root response whose first root is an array is classified and compared only through its first data value; a wrong later group-by root can be reported equal.
- **F08-2** (prior, not-checked) `eck/corpus/tools/groupby-twin.mjs:227` - The twin can exit zero when mandatory frontend cases are refused or not run, so a successful process does not enforce the specification's must-serve requirement.

### Unproven scenarios

- The merged-tree oracle numbers are not in the brief and were not rerun.
- No test shows a self-relation node or a join-column group whose target is deleted between the two reads.
- No served sum in the corpus was checked for an amountMicros whose imported f64 differs from numeric.
- The store-call net's treatment of pointed_at columns was not read.
- A digest object larger than 40,000 rows would be truncated at page 200; that size was not checked.
- git diff of d9509c322b^1..d9509c322b was not run.

### First-run checklist (observable)

_(none)_
