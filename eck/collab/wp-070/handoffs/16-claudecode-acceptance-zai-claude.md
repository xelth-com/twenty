# Handoff 16 - Claude (claude): acceptance-zai-claude

Date: 2026-11-24 19:30 local. Author: Claude (claude) (model glm-5.4, effort high), claude-cli 2.1.331.
Reviewer: ZAI-claude :: glm-5.4 [claude] (provider from roster, model from roster; engine claude (C:\users\dmytro\.local\bin\claude.exe), endpoint https://api.z.ai/api/anthropic (token from env ZAI_API_KEY); provider fingerprint 944a94557723; harness claude-cli 2.1.331).
Preflight: ok: env ZAI_API_KEY set.
Effort: high sent (requested high, mapping claude-v1, by caps-v1: engine:claude, any model; not confirmed by the provider). Consultation id: b2a58bee-cdcb-4a58-a98d-dc64a7b906b1.
Invocation: `codex-consult.ps1` (mode: new, sandbox: read-only, purpose: acceptance). Argv: `claude -p --output-format stream-json --verbose --restricted --strict-mcp-config --disable-slash-commands --tools Read,Grep,Glob --permission-mode dontAsk --model glm-5.4 --effort high --json-schema "{"$schema":"http://json-schema.org/draft-07/schema#","title":"codex-consult reply v1","type":"object","additionalProperties":false,"required":["schema_version","verdict","verdict_reason","reply_markdown","findings","prior_findings","unproven","first_run_checklist"],"properties":{"schema_version":{"type":"string","enum":["1"]},"verdict":{"type":"string","enum":["ACCEPT","HOLD","REJECT","ADVISE"]},"verdict_reason":{"type":"string"},"reply_markdown":{"type":"string"},"findings":{"type":"array","items":{"type":"object","additionalProperties":false,"required":["severity","locations","claim","trigger","evidence","verification","remedy","supersedes"],"properties":{"severity":{"type":"string","enum":["blocker","major","minor","note"]},"locations":{"type":"array","items":{"type":"object","additionalProperties":false,"required":["path","line"],"properties":{"path":{"type":"string"},"line":{"type":["integer","null"]}}}},"claim":{"type":"string"},"trigger":{"type":"string"},"evidence":{"type":"array","items":{"type":"object","additionalProperties":false,"required":["kind","reference","observation"],"properties":{"kind":{"type":"string","enum":["read-code","ran-command","inferred","assumed"]},"reference":{"type":"string"},"observation":{"type":"string"}}}},"verification":{"type":"string"},"remedy":{"type":"string"},"supersedes":{"type":"array","items":{"type":"string"}}}}},"prior_findings":{"type":"array","items":{"type":"object","additionalProperties":false,"required":["id","status","note"],"properties":{"id":{"type":"string"},"status":{"type":"string","enum":["fixed","still-open","not-checked","unknown-id"]},"note":{"type":"string"}}}},"unproven":{"type":"array","items":{"type":"string"}},"first_run_checklist":{"type":"array","items":{"type":"string"}}}}" --session-id b8bc3dae-ed93-458c-8b8f-a9f50279c8f2` (prompt on stdin).
Parent thread: (none - new thread; no thread of lineage ZAI-claude :: glm-5.4 in this task's ledger; other lineage(s): grok :: grok-4.7 [grok], alibaba-claude :: qwen4-max [claude], kimi :: kimi-code/k3.1-pro [kimi], openai :: gpt-6.2-sol). Result thread: `b8bc3dae-ed93-458c-8b8f-a9f50279c8f2` (source: events).
Brief: `eck/collab/wp-070/handoffs/15-fable-acceptance.md` (sha256 62a881bc6cbd). Reviewed: 2c66c30fa4, base 2c66c30fa4128c8f5bf5aae13335f5a1de115510, tree sha256 1e9383a5ddc0, 0 changed files.
Bridge outcome: usable reply. Wall time: 1985.8 s. Tokens: in 16249773 (cached 15902848), out 175929, reasoning 0.
Engine turns: 1 (claude -p, auth endpoint; model glm-5.4; init tools Glob, Grep, Read, StructuredOutput; permission denials 0).
Warnings: routing: no lab known for #16 grok :: grok-4.7 [grok] (its model id has no known vendor prefix) - it counts as a lab of its own; give its roster entry a "lab".
Timeout: 3600 s (the default of purpose acceptance); continuation after a timeout kill: up to 900 s. Range: `d9509c322b^1..3d5e903e58` - the range changes 63 files, 31433 lines (30386 insertions, 1047 deletions).
Verdict: HOLD - The engine and the oracle are sound by reading (no wrong answer found in the recorded space; invariants 3 and 4 hold in the code), but the package's own acceptance list is unmet - no stage-3 browser run and no full oracle re-verification on the merged tree after 2c - and two cheap proofs are still open (the database zone behind the 'of the' names; the unstable zone list). Findings: 1 blocker, 3 major, 2 minor, 2 note (F16-1..F16-8, tracked in `findings.json`). Structured reply: `handoffs/16-claudecode-acceptance-zai-claude.reply.json`.
Raw event stream: `handoffs/16-claudecode-acceptance-zai-claude.events.jsonl`.
Verbatim reply follows.

---

**Verdict: HOLD.** The engine and the oracle hold by reading: I found no input inside the recorded space that gets a wrong answer, and invariants 3 and 4 hold in the code. But the package's own acceptance list (`eck/docs/wp/WP-070-group-by.md:259-267`) is unmet: the stage-3 browser run, the full oracle re-verification on the merged tree after 2c, the council, and two cheap proofs (findings 2 and 3).

**Q1.** No wrong answer found. `dimension_value` (`crm-core/src/group_by/dimension.rs:184`), `bucket` (`date.rs:467`), `group_rows` and its cut (`group_by.rs:1173-1286`), `window` (`:1406`), `metrics.rs` and `shape_group` (`:1450`) serve only from the stored form or a recorded rule, and refuse elsewhere. Three things are served without a recording:
- Finding 3: the names of the 'of the' granularities are the UTC date of the instant (`date.rs:484`, `506-508`). Input: `eckProbesGroupBy(groupBy:[{createdAt:{granularity:DAY_OF_THE_WEEK}}])`; `createdAt` is 20:11-23:18 UTC.
- `offsetForRecords: 0.5` acts as 0 (`group_by.rs:829-835`); only 1.5 is recorded.
- Finding 6: a zone whose rules deviated only in 2022-2025.

**Q2.** Clean. Every sentence comes from `compat/group-by-rules.json` (`group_by.rs:76`, `:101`; `derive-groupby-rules.mjs --check`). The shapes of the reference's sentences appear nowhere in the group-by code of `crm-core`, `crm-exec` and `crm-gateway`, and the port's `group_by_args` is not on the path. Order (`crm-exec/src/lib.rs:361-382`): roots prepared, a group-by beside a validation answer refused, a validation answer skips the gate, permission decided, then the roots run; a validation answer returns before any read (`crm-exec/src/group_by.rs:308`); the target's readability is asked before the first store call (`:316-320`). The refusals raised after the read (`value`, `cut`, `capacity`, `relation`, `consistency`) are the kind decision 2 allows.

**Q3.** Sound. A name is served only where the probed list and the port's table both know it, spelled exactly, and it is neither recorded-refused nor unstable (`crm-exec/src/zones.rs:67-82`). The 2022a inference describes the name list, not the data the reference computes with; the decision survives that, since a 2021 rule that differs from the 2026/2028/2030 rule flags every zone changed by any release in between. Two gaps: findings 2 and 6.

**Q4.** Not a value, nor a decided order. `compare` checks every root and every key (`groupby-compare.mjs:443-469`), accepts a refusal only in its full envelope (`:295`), treats only tied runs as sets (`:352-432`) and wants a page's cursors to be its own (`:335`); `judge` voids an equality on a failed or moved digest and keeps a difference (`groupby-verdict.mjs:192-249`). What remains: the order inside a tie, or by a key the answer does not show; a non-frontend case that turns from equal into a refusal passes (finding 7); only recorded documents are sent; the imported side is not digested.

**Q5.** 1. Finding 1. 2. Finding 4: sorts the board's Sort menu offers. 3. `viewId` with a UUID (18 cases); the board does not send it. 4. A join-column grouping whose target is soft-deleted (`crm-exec/src/group_by.rs:502`).

**Findings, most severe first**
1. blocker: acceptance evidence missing.
2. major: `unstable` is re-derived by no test.
3. major, unproven: the 'of the' names assume a UTC database.
4. major, functional: three board sorts are refused.
5. minor: the byte budget is checked after the store answered.
6. note: the stability test samples three years.
7. minor: the twin's report does not name its reference; nothing must be served beyond the 24.
8. note: `offsetForRecords` 0.x.

Earlier findings: all fixed except F02-11 and F03-9 (calendar, not claimed), F09-5 (decided), and F02-4, F03-4, F07-9, F08-3 (narrowed; finding 5).

Not read: the test files beyond their names, the comparator and twin tests, 760 of the 790 recordings, the node planner of `select.rs` beyond its lenient places, the collation and order modules, the council's replies.

## Requested checks
- **RC1** (repository root, workspace-write, 1 min): `node eck/corpus/tools/probe-groupby-zones.mjs --unstable-only`, then `git diff --stat -- eck/compat/group-by-zones.json`. An empty diff settles finding 2 for the committed data.
- **RC2** (read-only, 2 requests): send `{ eckProbesGroupBy(groupBy:[{createdAt:{granularity:DAY_OF_THE_WEEK}}], limit:10) { totalCount groupByDimensionValues } }` with the API key to the reference and to our gateway. One Wednesday group on both sides settles finding 3; a Thursday group at the reference is a wrong answer today.
- **RC3** (read-only, at most 533 names, about 14 min at 40 a minute): for every name of `accepted` that is in neither `refused` nor `unstable`, send `eckProbesGroupBy(groupBy:[{createdAt:{granularity:DAY,timeZone:<name>}}], limit:100000) { totalCount groupByDimensionValues }` to both sides and compare the groups. Any difference names a wrongly served zone.
- **RC4** (workspace-write, a day): clean build of `3d5e903e58`, then the live twin (`--cases all --reference http://127.0.0.1:3411`), the store-call net and every oracle of the stage-1 table. The numbers of the first-run list.
- **RC5** (workspace-write, half a day): stage 3 in the browser, adding a sort by a field the card does not show and a sort that ties inside a column of more than ten cards. What the board shows settles finding 4.

---

### Findings

- **F16-1** [blocker] `eck/docs/wp/WP-070-group-by.md:259`, `eck/collab/wp-070/handoffs/15-fable-acceptance.md:58`, `eck/docs/notes/group-by.md:211` - Acceptance evidence required by the package's own list is missing: the stage-3 browser run has not been made since stage 1, no full verification (every oracle of the stage-1 table) was made on the merged tree after stages 2a to 2c, and the council has not accepted. Trigger: Calling WP-070 done on the live twin and the store-call net alone. Evidence: read-code: the acceptance list names the browser run of stage 3, every earlier oracle unchanged, and acceptance by the council (not on the supervisor's review alone); read-code: Not run since stage 1: the browser; a second full verification on the merged tree after 2c; read-code: the only run of every oracle (state replay, record replay, first boot, view twins) is the stage-1 table. Verify: RC4 and RC5, on binaries built from 3d5e903e58. Remedy: On a clean build of 3d5e903e58: the live twin over the 763 cases, the store-call net, every oracle of the stage-1 table, the tests, fmt, clippy and the fork guard; stage 3 in the browser; then the council.
- **F16-2** [major] `eck/corpus/tools/groupby-zones.test.mjs:28`, `eck/corpus/tools/probe-groupby-zones.mjs:60`, `eck/corpus/tools/probe-groupby-zones.mjs:15`, `eck/compat/group-by-zones.json:597`, `eck/crates/crm-exec/src/zones.rs:74` - The unstable list that decides which zones are served is computed once by the probe script and re-derived by no test: groupby-zones.test.mjs checks only that the list is a subset of accepted. A regenerated crm-port/data/tail_tz.json (another Node or ICU) or an edit of the rule leaves the committed list silently stale, and a zone whose rules differ from the reference's is then served with wrong day buckets. Trigger: tail_tz.json is regenerated, or unstable() is changed, without re-running probe-groupby-zones.mjs --unstable-only. Evidence: read-code: four tests: the recorded spellings, the consistency of the file (unstable is a subset of accepted), the Intl buckets --check and the rules --check; none computes unstable(); read-code: unstable() lives only in the probe script; --unstable-only rewrites the file and has no --check form; read-code: the header still describes the older rule (a last change of offset after 2022-03-01), not the signature comparison documented at lines 53-59. Verify: RC1; then the new test on a copy of tail_tz.json with one more unstable zone. Remedy: Move unstable() to a module; add a test that recomputes it from tail_tz.json and asserts equality with the committed list (unstable intersected with accepted); add a --check exit to the probe; correct the header comment.
- **F16-3** [major] `eck/crates/crm-core/src/group_by/date.rs:484`, `eck/crates/crm-core/src/group_by/date.rs:506`, `eck/docs/upstream/15-group-by-observed.md:194`, `eck/docs/wp/WP-070-group-by.md:97` - DAY_OF_THE_WEEK, MONTH_OF_THE_YEAR and QUARTER_OF_THE_YEAR of a DATE_TIME are served as names of the UTC date. The recordings of these names cover one instant of a DATE_TIME (closeDate, 17:05:34 UTC) and a DATE field, which pins the reference's database zone only to within about 6 hours of UTC; for an instant near midnight UTC the reference names the date of its own session zone. Trigger: A DATE_TIME field whose values lie within 6 hours of midnight UTC (eckProbe.createdAt: 20:11-23:18 UTC on 2026-11-18), grouped by DAY_OF_THE_WEEK (or by the month or quarter name at a period end), while the reference's database session zone is not UTC. Evidence: read-code: with no zone the offset is 0; read-code: the three names are taken from that UTC date; read-code: recorded on closeDate (17:05 UTC) and on the DATE field fDate only; read-code: computed without the time zone argument, in the database session's zone (UTC as far as the data can tell: closeDate is 17:05 UTC, which no zone within 6 hours of UTC can tell apart); assumed: not readable under eck/; a stock Postgres container runs in UTC. Verify: RC2: one read-only request to the reference for the weekday of a field with late-UTC instants. Remedy: Ask the reference once (RC2). If it answers the UTC weekday, record it as the proof. If not, refuse the three names for a DATE_TIME and keep them for a DATE.
- **F16-4** [major] `eck/crates/crm-core/src/group_by.rs:1106`, `eck/crates/crm-core/src/group_by.rs:1418`, `eck/crates/crm-core/src/group_by.rs:1069`, `eck/docs/wp/WP-070-group-by.md:145` - Three sorts a board's Sort menu offers end in a named refusal, so the board shows no cards: (a) by a field the card does not show, because a cursor of a record whose order key the node does not select is refused on the strength of one recording; (b) by a non-unique field (amount, probability, closeDate, createdAt) when a column of more than ten cards ties at the edge of the window; (c) by a SELECT, RATING, DATE, MULTI_SELECT or a relation's field. These are refusals, not wrong answers, but they keep the boards from being done. Trigger: A board sorted by createdAt with cards that do not show createdAt; sorted by amount with equal or null amounts around rank 10 of a column; sorted by stage. Evidence: read-code: a cursor is refused when the first path segment of a client order key is not a stored key of the node; read-code: the board's records document selects pageInfo { endCursor hasNextPage }; read-code: a tie of the client's keys at rank start or end is group-by (cut); read-code: records.order.desc and records.order.name.ties are served in principle but refused as cut; read-code: only Number, Uuid, Boolean, DateTime and Text keys are rankable; assumed: whether the frontend adds a sort field to the card is not readable under eck/. Verify: RC5 in the browser. Remedy: Serve (a) with the cursor form of records.probe.fSelect.null (the cursor holds the id only), after one more recording confirms it; for (b) record whether the reference's tie order is a function of the rows (by id, for instance) and serve it if it is; (c) belongs to the list path.
- **F16-5** [minor] `eck/crates/crm-exec/src/group_by.rs:357`, `eck/crates/crm-exec/src/group_by.rs:373`, `eck/docs/wp/WP-070-group-by.md:179` - The byte budget is counted only after Store::read has returned every projected row (up to 50,001). The projection keeps unselected wide values out, but a card that selects wide texts can make the store's result exceed 64 MiB in memory before the refusal. Stage 1b item 9 asks for the refusal before everything is held. Trigger: A board on an object whose card shows a long text field, with tens of thousands of matching records. Evidence: read-code: one store.read with LIMIT cap+1; the loop that sums bytes_of runs on the returned array; read-code: the select list is a projection of the keys the answer reads (that part of item 9 holds). Verify: An instrumented store with 50,000 rows each holding a 2 KB selected text: the peak memory before the group-by (capacity) answer. Remedy: Read in chunks (LIMIT and START under the same cap) or count the bytes in the statement, so that the refusal comes before the rows are held. Supersedes: F08-3, F07-9.
- **F16-6** [note] `eck/corpus/tools/probe-groupby-zones.mjs:77` - The stability test compares each zone's rules of 2021 with those of 2026, 2028 and 2030 only. A one-off deviation in another year (2022-2025, 2027, 2029) of an otherwise stable zone is invisible, and a row dated in that year would be bucketed by the port's rule where the reference used its older one. Trigger: A DATE_TIME row dated inside such a deviation, grouped by DAY or WEEK in that zone. Evidence: read-code: stable() loops over [2026, 2028, 2030] against the signature of 2021. Verify: List, for every served zone, the transitions of tail_tz.json between 2022 and 2035 whose month, week and hour differ from the zone's 2021 pattern. Remedy: Compare every year from 2021 to 2035 in stable().
- **F16-7** [minor] `eck/corpus/tools/groupby-twin.mjs:209`, `eck/corpus/tools/groupby-verdict.mjs:248` - The twin's report does not say which reference it compared with (--reference may be a stand-in that answers from the frozen recordings), and only the 24 frontend cases must be served: a regression that turns any other served case into an eck_unsupported refusal leaves the run green. Trigger: A run with --reference pointed at a stand-in, or a change that refuses a case that was equal. Evidence: read-code: the report holds started, cases, ours, objects, digests and results; no reference origin; read-code: only a case of part frontend must be equal; refusals elsewhere are counted, not failed; read-code: stage 2a's offline run used a stand-in for the reference. Verify: Run the twin against a stub that refuses one non-frontend case that is equal today; the exit code stays 0. Remedy: Write the reference's origin into the report; add a --must-serve list (the cases that were equal in the accepted run) and fail when one is refused.
- **F16-8** [note] `eck/crates/crm-core/src/group_by.rs:829` - offsetForRecords with a positive fraction below 1 (0.5) is served as offset 0. The reference is recorded for 1.5 (acts as 1), -1, null and values beyond Int only. Trigger: offsetForRecords: 0.5 with edges selected. Evidence: read-code: a positive float is truncated and returned, whatever its whole part. Verify: One read-only request to the reference with offsetForRecords: 0.5 on the documents of records.offset. Remedy: Refuse a fraction whose whole part is 0 until the reference's answer is recorded.

### Prior findings

- F02-1 - fixed - one projected read groups, counts and windows the rows (crm-exec/src/group_by.rs:346-395); a contradiction is asked once more and then refused (:323-335).
- F02-2 - fixed - an undecided cut is refused (crm-core/src/group_by.rs:1204-1213, 1268-1284, 1418-1439).
- F02-3 - fixed - by decision 2's wording: only permission and validation refusals are zero-table; a capacity refusal follows an allowed read.
- F02-4 - still-open - no per-group statement any more; one statement with LIMIT cap+1. Memory is still taken before the budget check (finding 5).
- F02-5 - fixed - offset_of and the rank window are made in Rust (crm-core/src/group_by.rs:819-852, 1406-1446).
- F02-6 - fixed - pageInfo gets no rows without edges (crm-core/src/group_by.rs:1460-1464; select.rs:1068-1082).
- F02-7 - fixed - sentences only from compat/group-by-rules.json; the port's group_by_args is not on the path; OpKind::Aggregate always (access.rs:301-336).
- F02-8 - fixed - the client keys of orderByForRecords are named only with edges selected (access.rs:316-326).
- F02-9 - fixed - live twin with digests before and after (groupby-twin.mjs:212, 237; groupby-verdict.mjs:139-169).
- F02-10 - fixed - text is ranked by the reference's collation (crm-core/src/group_by.rs:1327); sorts by SELECT, RATING, DATE and MULTI_SELECT stay refused (finding 4).
- F02-11 - still-open - the calendar is not claimed (decision 12); out of scope.
- F02-12 - fixed - decided: the second session sees the move after it asks again. The browser run is still to be made (finding 1).
- F02-13 - fixed - 763 cases by class and outcome; the 24 frontend cases must be served and equal (groupby-verdict.mjs:238-248).
- F03-1 - fixed - as F02-1: one read carries everything the answer needs of the object's own rows.
- F03-2 - fixed - list and JSON fields are refused for every aggregate; a null list is refused as a dimension (aggregate.rs:200-205; dimension.rs:188-193).
- F03-3 - fixed - every value a whole number below 2^53 and the magnitudes together below 2^53 (metrics.rs:201-228).
- F03-4 - still-open - narrowed to one IN list of distinct targets for a join-column grouping (crm-exec/src/group_by.rs:484-490); not measured.
- F03-5 - fixed - 763 cases by class; the 24 frontend replays compared as the comparator decides.
- F03-6 - fixed - unnest is refused (crm-core/src/group_by.rs:565-571).
- F03-7 - fixed - the probed list decides the spelling (crm-exec/src/zones.rs:67-82; date.rs:329-344).
- F03-8 - fixed - digests of ids and every column before and after the run.
- F03-9 - still-open - the calendar is not claimed; out of scope.
- F04-1 - fixed - the 24 replays are 16 C and 8 B and compared as such, not byte for byte.
- F04-2 - fixed - sum and avg only where exact (metrics.rs:245-314).
- F04-3 - fixed - one read (crm-exec/src/group_by.rs:346-395).
- F04-4 - fixed - offset_of (crm-core/src/group_by.rs:819-852).
- F04-5 - fixed - the rule 19 sentences come from the data file; edges without node are refused (select.rs:473-482); order refusals come before permission.
- F04-6 - fixed - amountMicros is a dimension only as an exact integer below 2^53 (dimension.rs:206-214).
- F04-7 - fixed - a text sort is served; no cap of 200 groups; viewId with a UUID is refused and the board does not send it.
- F04-8 - fixed - as decided.
- F04-9 - fixed - an instant outside 1970-2100 is refused by name (date.rs:477-484).
- F04-10 - fixed - a relation's sub-field is refused; the target is asked under its own audited access (access.rs:341-365).
- F04-11 - fixed - bare words only (dimension.rs:175-180, 223-239).
- F05-1 - fixed - an undecided cut is refused.
- F05-2 - fixed - one read.
- F05-3 - fixed - kinds come from the stored form; addressLat and addressLng, list counts and relation sub-fields are refused; the names use no zone. The parity of '' and null is the import's.
- F05-4 - fixed - the gate refuses what the port would accept; OpKind::Aggregate always.
- F07-1 - fixed - only tied runs are sets (groupby-compare.mjs:343-432).
- F07-2 - fixed - a failed or incomplete digest voids the run; no id fallback (groupby-verdict.mjs:139-169, 192-201). The imported side is still not digested, by design.
- F07-3 - fixed - a refused, not-run or credential-met frontend case fails the run; 401 and 403 are never compared.
- F07-4 - fixed - every root is compared; a group-by beside a validation answer is refused (crm-exec/src/lib.rs:361-370).
- F07-5 - fixed - contradicts() retries once and then refuses (crm-exec/src/group_by.rs:130-167, 433-435).
- F07-6 - fixed - strictly below 2^53, each value and the magnitudes together.
- F07-7 - fixed - a refusal only in the full envelope (groupby-compare.mjs:295-309).
- F07-8 - fixed - a page's cursors must be its own first and last edge's (groupby-compare.mjs:335-341).
- F07-9 - still-open - narrowed by the projection; the store's result is still held before the budget check (finding 5).
- F07-10 - fixed - the target's readability is asked under an access the gate audits (access.rs:341-365; tests/group_by.rs:1017-1052).
- F07-11 - fixed - only the join column of an active, ordinary many-to-one relation (crm-core/src/group_by.rs:618-634).
- F08-1 - fixed - every root and every key (groupby-compare.mjs:455-467).
- F08-2 - fixed - frontend cases must be served and equal.
- F08-3 - still-open - the read is a projection; the budget is still checked after the store returned (finding 5).
- F08-4 - fixed - the digest reads every column of every object a case reads.
- F09-1 - fixed - a refused frontend case fails the run.
- F09-2 - fixed - contradicts() covers the soft-deleted target between the reads.
- F09-3 - fixed - as F08-1.
- F09-4 - fixed - a difference stays different when the digest moves (groupby-verdict.mjs:224-229).
- F09-5 - still-open - decided not to change: a node's relations load as for a list; invariant 1 is about the grouped rows.
- F09-6 - fixed - a value at or beyond 2^53 is refused; a rounded import cannot be a safe integer.
- F09-7 - fixed - an unknown leaf in a node or in pageInfo is null (select.rs:499, 633-634).
- F12-1 - fixed - depends on the live class (groupby-verdict.mjs:214).
- F12-2 - fixed - a selected case not run fails the run (groupby-verdict.mjs:245).
- F14-1 - fixed - the objects of the filter and the orders are digested; an unreadable document voids the run (groupby-verdict.mjs:74-129, 220-221).

## Verdict: HOLD

The engine and the oracle are sound by reading (no wrong answer found in the recorded space; invariants 3 and 4 hold in the code), but the package's own acceptance list is unmet - no stage-3 browser run and no full oracle re-verification on the merged tree after 2c - and two cheap proofs are still open (the database zone behind the 'of the' names; the unstable zone list).

### Blockers

- **F16-1** `eck/docs/wp/WP-070-group-by.md:259`, `eck/collab/wp-070/handoffs/15-fable-acceptance.md:58`, `eck/docs/notes/group-by.md:211` - Acceptance evidence required by the package's own list is missing: the stage-3 browser run has not been made since stage 1, no full verification (every oracle of the stage-1 table) was made on the merged tree after stages 2a to 2c, and the council has not accepted. Verify: RC4 and RC5, on binaries built from 3d5e903e58. Remedy: On a clean build of 3d5e903e58: the live twin over the 763 cases, the store-call net, every oracle of the stage-1 table, the tests, fmt, clippy and the fork guard; stage 3 in the browser; then the council.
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
- **F17-1** (prior, not-checked) `eck/collab/wp-070/handoffs/15-fable-acceptance.md:58` - The package does not meet its own acceptance criteria because the browser stage and a second complete verification of the merged tree after stage 2c have not run.
- **F18-1** (prior, not-checked) `eck/corpus/tools/groupby-compare.mjs:197` - The twin treats an orderBy key that the response does not contain as a tie, so a wrong group order compares equal. order.opp.agg.sum.asc orders five stage groups by sumAmountAmountMicros and selects only totalCount and groupByDimensionValues. groupKeyValue returns undefined, tiesOf marks every neighbour tied, the pinned class is C, and compareGroups pairs the groups as a set. Invariant 6 (the twin cannot call a wrong answer equal) is false for that served case. Reversing the five groups leaves the set of dimension values and counts unchanged.

### Unproven scenarios

- Rows written by our own write path (an empty text, an empty composite part, the order of a multi-select) and grouped later: the parity with the reference's raw values is known for imported rows only.
- The aggregates and dimensions of the 42 objects no recording asks (open point 9 of the observation).
- avg of a currency whose exact quotient has 17 or more significant digits: the scale of the reference's decimal division is not recorded.
- The duplicate-root sentence (crm-gateway/src/native.rs:664-669) is recorded as Admin only; its place against a permission refusal is not recorded.
- The port's zone table (ICU 77.1) against the reference's data for instants of 2022-2025.
- Whether the stock board adds a sort field to the card: the whole of stage 3, never run on this tree.
- The retry path (two reads of the object's table) under real concurrency: exercised by tests only.
- countUniqueValues over a column that holds '' (no recording).

### First-run checklist (observable)

- [ ] Twin: `RESULT: ok`, exit code 0, `cases: all`, started with `--reference http://127.0.0.1:3411`; by class equal A 91, B 164, C 254, D 10; refused 27, 41, 126, 50.
- [ ] Twin console: `different: 0; drifted: 0; credential failures: 0; not run: 0` and `digests moved: none; run void: no`.
- [ ] Twin reasons: cut 106, aggregate 47, relation 37, view 18, dimension 8, value 7, date 4, records-order 2, selection 1, REST 10, list filter 3, parse 1 (244 in all).
- [ ] Twin frontend line: 24 cases, 24 expected, 24 equal.
- [ ] Requests: reference 891, ours 891, failed sign-ins 0; no `sign-out ... failed` line.
- [ ] Digest rows equal before and after: opportunities 150, tasks 1800, companies 599, people 1200, eckProbes 327 (two soft-deleted).
- [ ] Gateway log: `served natively` for OpportunitiesGroupByRecords and OpportunitiesGroupByAggregates; no `the store failed`; every refusal's reason starts with `group-by (`.
- [ ] Store-call net: `4663 cases ... 0 wrong`.
- [ ] Tests: crm-core lib 195, crm-exec group_by 35, crm-gateway native 19, node --test 46 passed; fmt and clippy clean; fork guard OK.
- [ ] Binaries copied out of a `cargo clean -p` build of 3d5e903e58; the gateway's listener checked by process id.
- [ ] Browser: the Opportunities board By Stage shows five columns with their cards and the figures CUSTOMER 7725000000000, SCREENING 13110000000000, MEETING 37800000000000, NEW 16410000000000, PROPOSAL 31125000000000; the Tasks board By Status shows three columns.
- [ ] Browser: a column scrolls to its second window (offsetForRecords 10); a text-sorted board shows its cards; a dragged card is in its new column; a second session shows it after it asks again; a grouped table shows its header counts.
- [ ] Earlier oracles: state replay 93/0/0/0; record replay 392 equal, 92 unsupported, 0 different; first boot People 80 rows; view twin 564/358/126/80/0.
