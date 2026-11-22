# Handoff 03 - Kimi (kimi): framing-kimi

Date: 2026-11-23 00:01 local. Author: Kimi (kimi) (model kimi-code/k3.1-pro, effort tier in the model id), kimi-cli (version unknown).
Reviewer: kimi :: kimi-code/k3.1-pro [kimi] (provider from roster, model from roster; engine kimi (C:\Users\Dmytro\.kimi-code\bin\kimi.exe); provider fingerprint 282da20c8e15; harness kimi-cli (version unknown)).
Preflight: ok: signed in (usable reply 46 min ago).
Effort: nothing sent (requested high, mapping model-tier, by caps-v1: engine kimi, the tier is part of the model id; not confirmed by the provider). Consultation id: 3c25ea0a-6c6d-47be-aba5-0c8ae84749a9.
Invocation: `codex-consult.ps1` (mode: new, sandbox: read-only, purpose: framing). Argv: `kimi -p Your brief is the file C:\Users\Dmytro\AppData\Local\Temp\codex-consult-prompt-5ee61dd566b84a6c8d929c178bbc8ab0.txt. Read it completely first, then follow it; answer in the format it requires. --output-format stream-json -m kimi-code/k3.1-pro` (a pointer to the prompt file, inline in argv: --prompt).
Isolation: the reviewer ran in a throwaway git worktree `C:\Users\Dmytro\AppData\Local\Temp\c3-kimi-wt-a469e991731d4c1bb42041930728122a` of HEAD ec6e94926fda (removed after the run).
Parent thread: (none - new thread). Result thread: `session_ad713d5f-ca9d-4ed1-a1c7-c568e7c7a129` (source: events).
Brief: `eck/collab/wp-070/handoffs/01-fable-framing.md` (sha256 b6138ba05ec7). Reviewed: ec6e94926f, base ec6e94926fda59ad0e94e275e2b0af9832fa6510, tree sha256 f52f52884ec0, 0 changed files.
Bridge outcome: usable reply. Wall time: 969.8 s. Tokens: not reported by kimi.
Engine turns: 1.
Timeout: 1800 s (the default of purpose framing); continuation after a timeout kill: up to 900 s.
Verdict: ADVISE - The Rust-first design is viable, but snapshot consistency, aggregate fidelity, ported-input gating, and acceptance oracles need changes before implementation. Findings: 2 blocker, 6 major, 1 minor, 0 note (F03-1..F03-9, tracked in `findings.json`). Structured reply (prompt-only transport): `handoffs/03-kimi-framing-kimi.reply.json`.
Raw event stream: `handoffs/03-kimi-framing-kimi.events.jsonl`.
Verbatim reply follows.

---

**Highest risk: Decisions 2–3 can return a mixed-snapshot answer.** Each `StandaloneStore::read` starts a new read-only transaction. If a row changes between the projection and `IN $ids` reads, its old group/count can be paired with its new node; the second query checks neither membership nor `rev`. This violates serve-or-refuse. Carry the global store sequence from the first read through the final relation read and retry the whole request on change, with bounded attempts then `eck_unsupported`; alternatively provide a transaction-scoped executor API.

## Q1

One Rust projection is the right initial design: SQL bucketing would duplicate raw-value, time-zone, and collation semantics. Keep the 50,000-row refusal, but add projected-byte, selected-column, group, output, and time budgets; a row cap alone does not bound memory. A later hybrid using SurrealQL `GROUP BY` for simple scalar aggregates is an option only after measurements show the need, not as a second semantics engine now.

Decision 6 is not implementable universally as written. Empty arrays become null in the canonical store, so some count/percentage/distinct aggregates cannot distinguish empty from null. Preserve that provenance or refuse those aggregates. Specify exact decimal accumulation and final JavaScript-number conversion for `sum`/`avg`; make `countTrue`/`countFalse` explicit too.

## Q2

Statements inside one current `Store::read` do share a snapshot; the whole proposed answer does not, because projection, nodes, and relations use separate calls. The trait should state whatever snapshot guarantee is relied upon.

No evidence establishes a safe `IN`-list or statement-count threshold. The existing `read_page` deliberately avoids `IN` for performance. Better: rank rows in Rust, then fetch only the selected page ids—at most ten per kept group—through the existing record-id mapping approach. This removes per-group statements and makes Decision 9's 200-group refusal unnecessary, subject to resource budgets. Choose between this and SQL grouping using the requested measurements, not intuition.

## Q3

Treat the port as a candidate parser/validator, not permission to serve everything it accepts. Gate behavior by argument and selection context: unknown root/node/pageInfo fields are recorded as null, while `edges { nope }` is a recorded server fault. Explicit `unnest` is accepted by the port but absent from the recordings, so refuse it by name. Centralize exact error envelopes and dynamic-message formatting; use `eck_unsupported` whenever the branch or wording is not established. Validate time-zone spelling separately before calling `tail_zoned`.

## Q4

Decision 7 is safe for the observed frontend because it looks groups up by dimension value. Decision 8 is safe for current callers: `viewId` is declared but never supplied. Decision 9's 200-group refusal can be reached by a sufficiently wide custom board, although the corpus does not demonstrate one. Text sorting is also a stock board gesture; either serve it using the existing collation machinery or declare that limitation explicitly.

## Q5

Totals cannot prove that data is unchanged: rows outside returned groups can move while totals remain equal. Use immutable, content-addressed fixture generations with full canonical read-set hashes, including ids, values, and soft deletion. On mismatch, never compare against the old exact answer; obtain a fresh read-only reference answer or mark the case incomparable. Historical cases without adequate fingerprints therefore need live comparison or exclusion.

## Q6

Fix acceptance before coding: 708 excludes all 55 class-D recordings, and the 24 frontend cases are C/D, so byte-for-byte comparison contradicts Decisions 3 and 7. Run all 763 A–D cases with their semantic comparators, plus applicable E comparisons, and predeclare required served/refused coverage so wholesale refusal cannot pass.

Start with one end-to-end board slice and a fault-injected concurrent-write test before expanding the pure matrix. Add calendar browser acceptance—the calendar remains source-only—and clarify whether “second session follows” means reload or live refetch, which is otherwise out of scope.

## Requested checks

- RC1 — For finding #4: in `eck`, workspace-write, add a temporary SurrealDB 4.0.1 probe and run it with `cargo test -p crm-store --test store <probe> -- --ignored --nocapture`; test 1/10,000/50,000 bound ids, 1/200/201 statements, and offsets -1/1.5/2147483648. Observe correctness, elapsed time, memory, and errors; budget 45 minutes.
- RC2 — For finding #1: in `eck`, workspace-write, add an executor fault-injection test that pauses between projection and node reads, applies a group-changing write, and asserts retry or named refusal rather than an answer. Run the focused `crm-exec` test; budget 30 minutes.

---

### Findings

- **F03-1** [blocker] `eck/docs/wp/WP-070-group-by.md:45`, `eck/docs/wp/WP-070-group-by.md:53`, `eck/crates/crm-store/src/standalone.rs:583` - The projection and node reads can combine groups and aggregates from one store state with nodes from another, producing an answer that never represented one request snapshot. Trigger: A record is created, removed, soft-deleted, filtered differently, or moved between groups after the projection read and before the id-based node read. Evidence: read-code: Every Store::read call begins and ends its own read-only transaction.; read-code: The design makes separate projection and node calls and fetches by previously obtained ids without revalidating membership or revisions. Verify: Pause execution between the two reads, apply a group-changing write, and confirm that the response is retried or refused rather than returned. Remedy: Guard the entire operation, including relation loads, with the global store sequence and bounded whole-request retry; refuse on repeated movement, or introduce a transaction-scoped execution API.
- **F03-2** [blocker] `eck/docs/wp/WP-070-group-by.md:69`, `eck/crates/crm-core/src/document.rs:200`, `eck/crates/crm-core/src/aggregate.rs:17` - The canonical store loses empty-versus-null information required by some recorded array aggregates, so Decision 6 cannot always compute the reference answer from its projection. Trigger: An ARRAY, MULTI_SELECT, or similar stored value is an empty container in the reference and an aggregate asks for emptiness, non-emptiness, percentage, or distinct values. Evidence: read-code: Canonicalization converts an empty ARRAY or MULTI_SELECT to null.; read-code: The existing aggregate implementation explicitly refuses list/JSON fields because Postgres emptiness differs from this store.; read-code: The reference serves countUniqueValues, countEmpty, countNotEmpty, and percentage aggregates for ARRAY fields. Verify: Compare null and genuinely empty-array rows for every count/percentage/distinct aggregate and show whether the local projection can distinguish them. Remedy: Preserve empty-container provenance in the import/store format, or refuse every affected aggregate by name until that information exists.
- **F03-3** [major] `eck/docs/wp/WP-070-group-by.md:69`, `eck/contract/v2.59.3/group-by/aggs/aggs.field.eckProbes.FNumber.json:48` - Decision 6 specifies aggregate result types but not the numeric accumulation and coercion semantics; straightforward f64 accumulation can differ from exact numeric accumulation followed by one final JavaScript-number conversion. Trigger: Large integers beyond 2^53, mixed-magnitude decimals, cancellation, or sufficiently many values are summed or averaged. Evidence: read-code: Recorded aggregates include values around 1e21 and long decimal expansions.; read-code: The ported response formatter converts numeric strings to JavaScript-like numbers at output time. Verify: Run exact-decimal reference vectors and adversarial local vectors through the chosen accumulation algorithm and compare serialized results. Remedy: Specify and implement exact decimal or otherwise proven-equivalent accumulation, with one final output conversion; add large-value and mixed-magnitude goldens and explicitly cover countTrue/countFalse.
- **F03-4** [major] `eck/docs/wp/WP-070-group-by.md:53`, `eck/crates/crm-exec/src/lib.rs:949` - Binding every id of every group is an unmeasured scaling risk, and the 200-group cap does not bound the size of an individual IN list. Trigger: One retained group contains most of 50,000 projected rows, or many groups produce a large multi-statement call. Evidence: read-code: The existing page reader uses record-id mapping and documents an IN scan as about seven times slower on 21,000 records.; read-code: The draft instead supplies all group ids to one statement per group and introduces an arbitrary statement-count limit. Verify: Execute the proposed query shapes at the requested size matrix and measure correctness, time, memory, and database errors. Remedy: Select each group's ten page ids in Rust and batch only those ids through the record-mapping reader; retain explicit byte, work, and output budgets.
- **F03-5** [major] `eck/docs/wp/WP-070-group-by.md:95`, `eck/docs/wp/WP-070-group-by.md:103`, `eck/contract/v2.59.3/group-by/twin-cases.json:3` - The acceptance oracle is internally inconsistent: 708 cases exclude class D, and the 24 frontend replays cannot all be byte-exact under the deliberately different undefined orders. Trigger: Acceptance is assessed using the draft's stated counts and byte-for-byte frontend rule. Evidence: read-code: Classes A+B+C total 708 and class D contains another 55 recordings.; read-code: Frontend records cases are classified D; the summary also classifies frontend replays as C or D.; read-code: The draft simultaneously limits the twin to 708 and demands byte-for-byte frontend replays. Verify: Generate acceptance counts directly from twin-cases.json and apply each class's comparator to the frontend subset. Remedy: Run all 763 A–D cases with semantic C/D comparison, include applicable E comparisons separately, and define an explicit served/refused coverage baseline.
- **F03-6** [major] `eck/docs/wp/WP-070-group-by.md:62`, `eck/crates/crm-port/src/group_by_args.rs:625` - Following the ported processor without a separate recorded-capability gate would serve explicit unnest behavior that the observation never recorded. Trigger: A caller sends groupBy containing an ARRAY or MULTI_SELECT definition with unnest:true. Evidence: read-code: The port accepts explicit unnest on array-kind fields.; read-code: A search of the recordings found no request member named unnest; validate.multi.unnest actually uses two ordinary groupings. Verify: Send an explicit unnest request through the planned capability gate and require eck_unsupported until a corresponding recording exists. Remedy: Add a post-port allowlist keyed to observed behavior; do not infer runtime support solely from ported source behavior.
- **F03-7** [major] `eck/docs/wp/WP-070-group-by.md:48`, `eck/crates/crm-port/src/tail_zoned.rs:325`, `eck/docs/upstream/15-group-by-observed.md:349` - Directly using tail_zoned for time-zone validation would accept inputs for which group-by has a recorded exact refusal. Trigger: A DATE_TIME grouping uses timeZone:"europe/berlin" or another case-variant/fixed-offset form. Evidence: read-code: Zone lookup is case-insensitive and accepts fixed-offset identifiers.; read-code: The reference rejects lowercase europe/berlin with INVALID_TIMEZONE and an exact message. Verify: Replay every recorded invalid-zone case through the adapter before any bucketing occurs. Remedy: Add a group-by-specific exact-case IANA validator that excludes unrecorded offset forms, then use tail_zoned only for arithmetic.
- **F03-8** [major] `eck/docs/wp/WP-070-group-by.md:84`, `eck/docs/upstream/15-group-by-observed.md:395` - Agreement with recordings' totals cannot establish that their underlying data is unchanged or that exact replay remains valid. Trigger: Rows outside returned groups, non-total fields, ordering keys, or node values change while aggregate totals stay constant. Evidence: read-code: Group cuts can be silent, class D has undecided record order, and the dump used for independent checks is not in the repository.; read-code: Decision 12 names only totals as the proof before deciding which recordings moved. Verify: Change a row outside a limited answer while preserving totals and show that the proposed freshness test still labels the recording current. Remedy: Fingerprint complete canonical read sets per fixture generation; without historical fingerprints, refresh from the live reference or mark affected old cases incomparable.
- **F03-9** [minor] `eck/docs/wp/WP-070-group-by.md:97`, `eck/docs/upstream/15-group-by-observed.md:401` - Browser acceptance omits the calendar even though it is an objective and its exact document remains unrecorded. Trigger: The package passes the listed browser checks without ever exercising a calendar request. Evidence: read-code: The browser stage covers boards and grouped tables but not calendars.; read-code: The calendar document is explicitly open because it came from source only. Verify: Drive a stock calendar through a visible-range navigation and capture its actual request and response. Remedy: Add a read-only calendar corpus and browser acceptance for its records, time-zone buckets, default group limit, and paging fields.

### Prior findings

_(none)_

## Verdict: ADVISE

The Rust-first design is viable, but snapshot consistency, aggregate fidelity, ported-input gating, and acceptance oracles need changes before implementation.

### Blockers

- **F03-1** `eck/docs/wp/WP-070-group-by.md:45`, `eck/docs/wp/WP-070-group-by.md:53`, `eck/crates/crm-store/src/standalone.rs:583` - The projection and node reads can combine groups and aggregates from one store state with nodes from another, producing an answer that never represented one request snapshot. Verify: Pause execution between the two reads, apply a group-changing write, and confirm that the response is retried or refused rather than returned. Remedy: Guard the entire operation, including relation loads, with the global store sequence and bounded whole-request retry; refuse on repeated movement, or introduce a transaction-scoped execution API.
- **F03-2** `eck/docs/wp/WP-070-group-by.md:69`, `eck/crates/crm-core/src/document.rs:200`, `eck/crates/crm-core/src/aggregate.rs:17` - The canonical store loses empty-versus-null information required by some recorded array aggregates, so Decision 6 cannot always compute the reference answer from its projection. Verify: Compare null and genuinely empty-array rows for every count/percentage/distinct aggregate and show whether the local projection can distinguish them. Remedy: Preserve empty-container provenance in the import/store format, or refuse every affected aggregate by name until that information exists.
- **F02-1** (prior, not-checked) `eck/docs/wp/WP-070-group-by.md:53` - Separate transactions for group membership, record hydration and relations can return a response that combines incompatible row versions.
- **F02-2** (prior, not-checked) `eck/docs/wp/WP-070-group-by.md:72` - Sorting groups by raw value before an unordered cut can change the returned group membership, and an aggregate tie crossing a cut creates the same problem.
- **F02-3** (prior, not-checked) `eck/docs/wp/WP-070-group-by.md:47` - The proposed projection overflow refusal requires a table read, which conflicts with the fixed zero-table refusal invariant.
- **F05-1** (prior, not-checked) `eck/docs/wp/WP-070-group-by.md:72` - Decisions 7 and 3 substitute an engine order for an order the recordings call undefined, then cut. The resulting proper subset is a different answer: limits.none is class C and keeps 50 of 599 company-name groups, limits.people.email.default is class C and keeps 50 of 1,200 groups, and records.noorder.1 is class D and keeps an unordered page of 10 records. Set comparison does not make that subset contract-free.

### Unproven scenarios

- The exact SurrealDB 4.0.1 failure or timeout threshold for large IN bindings and hundreds of statements was not measured.
- The corpus does not establish whether a stock workspace can present more than 200 visible groups or a calendar range exceeding 50 day groups.
- No live concurrency, large-memory, or current-reference-data check was run; conclusions about those are code- and recording-based.
- The frequency and exact request shape of a user-selected text sort on a board were not recorded, although the frontend gesture is described from source.

### First-run checklist (observable)

_(none)_
