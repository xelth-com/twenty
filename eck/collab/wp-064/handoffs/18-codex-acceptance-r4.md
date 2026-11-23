# Handoff 18 - Codex: acceptance-r4

Date: 2026-11-23 11:43 local. Author: Codex (model gpt-6.2-sol, effort high), Codex CLI 0.169.0.
Reviewer: openai :: gpt-6.2-sol (provider from -Provider, model from -Model; endpoint (default), wire_api: (default); provider fingerprint 56d97b6ece36; harness codex-cli 0.169.0).
Preflight: ok: Logged in using ChatGPT.
Roster: C:\Users\Dmytro\.codex\codex-consult-roster.json - entry 2 of 17 for -Provider openai (nothing applied).
Effort: high sent (requested high, mapping openai, by caps-v1: builtin:openai, any model; not confirmed by the provider). Consultation id: ae7c8193-8277-414f-b43a-482a6f6e58f0.
Invocation: `codex-consult.ps1` (mode: new, sandbox: read-only, purpose: acceptance). Argv: `codex exec --sandbox read-only --color never --json -m gpt-6.2-sol -c features.multi_agent=false -c agents.enabled=false -c model_reasoning_effort="high" -c model_provider="openai" -o C:\Users\Dmytro\AppData\Local\Temp\codex-consult-last-d41817e77caf4ef08e467c8be28ce584.md --output-schema C:\Users\Dmytro\.codex\c3\schemas\consult-reply.v1.json -` (prompt on stdin).
Parent thread: (none - new thread). Result thread: `01a207f8-e5d9-7241-960a-193788df7554` (source: events).
Brief: `eck/collab/wp-064/handoffs/17-fable-acceptance-round4.md` (sha256 4fa85d0e43a5). Reviewed: a45ca6d2cd, base a45ca6d2cdeaed756ee9a8a0895d4c9a45d12380, tree sha256 5abc833e1322, 0 changed files.
Bridge outcome: usable reply. Wall time: 543.3 s. Tokens: in 1147001 (cached 1058816), out 9891, reasoning 1869.
Quota (rollout): 5h 29% until 15:24; wk 52% until Nov 29; this run 1147001 input tokens (1058816 cached) in 19 calls, max 85695 per call of 475000; sub-agents 0; sub-agents off (features.multi_agent=false, agents.enabled=false); budget 90 % of the 5-hour window.
Timeout: 3600 s (the default of purpose acceptance); continuation after a timeout kill: up to 900 s. Range: `08038b9b9c^1..08038b9b9c` - the range changes 7 files, 578 lines (454 insertions, 124 deletions).
Verdict: HOLD - Stage 5 can forward a malformed document that names a view mutation, and the required fresh-base state replay has yet to show 93/93. Findings: 1 blocker, 0 major, 1 minor, 0 note (F18-1..F18-2, tracked in `findings.json`). Structured reply: `handoffs/18-codex-acceptance-r4.reply.json`.
Raw event stream: `handoffs/18-codex-acceptance-r4.events.jsonl`.
Verbatim reply follows.

---

## Q1. Round‑3 findings

- **F14-1 resolved.** `state/write.rs:521–535` caches completed checks by fragment, concrete type and depth. The active path detects cycles, and `:469` limits depth to 24. The shared-descendant and depth/cycle fixtures are in `tests/view_writes.rs:1283` and `:1320`.
- **F14-2 resolved for the reported false refusals.** `state.rs:585–636` skips comments and string contents in the fallback shared by single requests and unreadable batch members. `tests/routing.rs:535` covers ordinary routing and named refusal in both upstream configurations. Recovery at a broken string has a separate regression in finding #1.
- **F14-3 partly resolved.** The fixtures run before the script’s own URL checks and directory creation. I observed four `ok` lines and exit 0 with a rejected `--ours` URL and an existing file as `--out`. Setting `ECK_PERM_LOCAL=1` with the reference on port 3411 still exits 1 before any fixture because the static import at `view-live-twin.mjs:44` runs the guard at `perm-lib.mjs:24`.
- **F15-1 and F16-1 resolved.** `stream.rs:505–525` checks cut and expiry after the liveness await, before either timer payload. The tests at `:1049` and `:1077` require EOF after a cut or elapsed deadline while the check is pending.
- **F15-2 and F16-2 resolved.** `stream.rs:235–239` now says overflow cuts the registration immediately and drops queued frames, matching the publish path and its overflow test.

## Q2. Stage‑5 regressions

**Finding #1 blocks acceptance.** The scanner’s backslash branch can skip a bare LF or CR in an unterminated ordinary string. The next line is then scanned as string contents, so a view mutation name there can be missed and the unreadable request sent along the upstream path. An ordinary unterminated string without that escape recovers at the line break. A line break does not terminate a block string, and a comment stops at either line-ending byte. The finding establishes a routing violation. Upstream execution of such a request was not demonstrated.

The fragment cache distinguishes type and depth, and it records success only after checking the body. I found no cycle accepted through reuse. The reported recorded twin retained **564 / 358 / 126 / 80 / 0**, with recorded depths of four to five. The timer recheck uses the deadline’s monotonic clock and advances the timer after a live tick. I found no new premature closure or busy loop. The two initial SSE chunks still bypass cut and expiry checks, a pre-existing exception to invariant 5 described in finding #2.

## Q3. State replay

The five old-base differences are documented as opaque hash-token drift across the five `FindMinimalMetadata` sessions. That points to a fresh import. Overall acceptance item 4 and the decision in `state.md:76` keep the replay as an evidence gate. Run it against the fresh WP‑070 base before another mutating reference run. Require **93 equal, zero refused, zero forwarded, zero different**.

I read all seven path diffs, the named round‑3 replies and relevant document and implementation ranges under `eck/`. I did not read the raw run reports, full schema or corpus, or every older implementation and test. I ran the two offline self-check variants. Rust, browser, twin and replay results cited here are from the repository records.

## Requested checks

- **RC1** — `eck/`, workspace-write, one routing fixture. Extend the existing upstream-stub test to cover malformed ordinary-string recovery at LF, CR and CRLF with a view field name on the following line, for single requests and batches. Observe named refusal, zero forwards and zero stale marks. See finding #1.
- **RC2** — repository root, read-only, one offline invocation. Set `ECK_PERM_LOCAL=1` and `ECK_REFERENCE=http://127.0.0.1:3411`, then run `node eck/corpus/tools/view-live-twin.mjs --self-check --out eck/Cargo.toml`. Require four `ok` lines and exit 0. See F14-3.
- **RC3** — repository root, read-only against the running fresh-base gateway and reference, one 93-case replay. Run `node eck/corpus/tools/native-state-replay.mjs --key-file <reference-key-file> --b-key-file <gateway-key-file> --gateway <fresh-base-host:port>`. Require `TOTAL requests 93, equal 93, refused 0, forwarded 0, different 0`.

---

### Findings

- **F18-1** [blocker] `eck/crates/crm-gateway/src/state.rs:619`, `eck/crates/crm-gateway/src/state.rs:365`, `eck/crates/crm-gateway/src/state.rs:558`, `eck/crates/crm-gateway/src/proxy.rs:335` - Stage 5’s fallback scanner can miss a view mutation name after an unterminated ordinary string and send the unreadable request through ordinary upstream routing, violating invariant 1. Trigger: A broken ordinary string ends with a backslash immediately before a bare LF or CR, and the next line contains a view mutation name before the scanner reaches another quote or line break. Evidence: read-code: The ordinary-string branch stops when it sees CR or LF, but the backslash branch advances by two bytes without checking the byte it skips.; read-code: A scanner miss on an unreadable single request returns Forward directly. An unreadable batch member shares the scanner, and an otherwise unrecognized batch takes the stale-and-forward path with an upstream.; inferred: Skipping a one-byte line ending keeps the scanner inside the string on the next line. With CRLF it still encounters the LF, so recovery depends on line-ending encoding. Verify: Extend the existing routing regression test to verify consistent malformed-string recovery across LF, CR and CRLF in single requests and batches. Require local named refusal and zero forwards or stale marks for recovered view names. Remedy: Treat CR and LF as recovery boundaries even after a backslash in an ordinary string. Keep block-string and comment handling separate.
- **F18-2** [minor] `eck/crates/crm-gateway/src/stream.rs:464`, `eck/crates/crm-gateway/src/stream.rs:468` - The initial SSE comment and empty next frame can be emitted after a registration is cut or its deadline expires. This predates stage 5 and is an exception to the stated stream invariant. Trigger: The response is created and its registration is cut or its deadline passes before the first or second body poll. Evidence: read-code: The body begins at Step::Comment, then emits Step::Next. Only Step::Live checks cut or selects on the deadline.; read-code: The runtime change adds a check to the live timer arm. The two initial response steps are unchanged. Verify: Open a test response, cut its registration before the first poll and between the first two chunks in separate cases, and require EOF. Repeat with deadline expiry. Remedy: Check cut and the monotonic deadline before emitting either initial chunk.

### Prior findings

- F02-3 - still-open - Mark reconciliation distinguishes landed, unchanged and unknown outcomes. The commit classifier still accepts free text at standalone.rs:1619, and an unchanged mark can preserve that Moved result without a typed rollback acknowledgement. This corrects the round‑3 disposition.
- F02-4 - fixed - write.rs:202–210 acquires the writer lock and recomputes the caller before reading state on each attempt. The retained Moved fixture revokes VIEWS between attempts.
- F02-6 - fixed - The recorded reference test establishes workspace-wide delivery for the restricted-object WORKSPACE view lifecycle. Admin and the restricted subscriber received three identical whole frames.
- F02-8 - fixed - The drop guard checks the registration serial before removal, so it cannot unregister a replacement that reused its ID.
- F02-9 - still-open - The rule refuses an explicit foreign view and import rejects mixed workspaces. A uniformly foreign import still lacks an independent expected-workspace check under the accepted import-key contract.
- F02-11 - fixed - Carried forward from round 3. Import and stored-control decoding reject duplicate collection names. Stage 5 leaves both paths unchanged.
- F02-12 - fixed - crm-store/src/state.rs:365–396 rejects missing format‑2 control and mismatches in view-row, entity or root counts.
- F03-2 - still-open - Returned commit errors reconcile by change ID. Process or task death before publication can still lose the live announcement under the documented deployment limit.
- F03-4 - still-open - Reference parity is established for create, rename and destroy frames. That observation does not cover child-filter values sent to the object-restricted subscriber.
- F03-5 - fixed - The supported embedded mode now has concurrent store and gateway tests and commit-outcome injection. Two processes writing one store remain outside the supported deployment.
- F03-6 - fixed - Carried forward from round 3. The importer propagates ingest_rest errors for missing or non-string IDs and accumulated duplicate IDs before replacement.
- F04-2 - still-open - A readable mark reconciles a returned error. Death after durability still leaves a publication gap, and Unknown after a failed mark read provides no general client-retry deduplication.
- F04-3 - fixed - The retained store test races eight callers per revision across five revisions and requires one winner, Moved losers and contiguous unduplicated events.
- F04-4 - fixed - The supported rules do not emit overlapping remove and put effects, and the retained recorded-rule fixture checks that property. Synthetic overlapping effects would still change ord and absent keys.
- F04-5 - still-open - The retained retry test proves one create lands with response, storage and event IDs agreeing. It passes an explicit ID and never compares discarded and winning generated IDs.
- F05-2 - fixed - A returned commit error with a matching mark is answered and announced once. An unreadable mark returns explicit Unknown and cuts streams.
- F10-1 - fixed - The queued metadata branch rechecks cut and expiry after asynchronous liveness. The retained barrier tests cover both transitions.
- F10-3 - fixed - The live proof still compares the complete masked documents, preserving row order and multiplicity. The moved offline comparator passed all four fixtures.
- F10-4 - fixed - Overflow cuts the evicted registration immediately. Its queued frames end at EOF while a healthy subscriber continues.
- F11-1 - fixed - Both live response branches now recheck cut and expiry after liveness returns, including the timer residual identified in round 3.
- F14-1 - fixed - Completed fragment checks are reused by fragment, concrete type and depth. Active fragment/type pairs detect cycles, and selection depth is capped at 24.
- F14-2 - fixed - The shared fallback skips string literals, block strings and comments for the reported false-refusal trigger. Finding #1 covers a new false negative in malformed-string recovery.
- F14-3 - still-open - Partial. The main module’s guards and mkdir are bypassed, but its eager perm-lib.mjs import still validates the live environment. The control/reference combination exited 1 before any fixture.
- F15-1 - fixed - The timer branch rechecks cut and elapsed deadline before emitting either keepalive payload, with regression tests for both conditions.
- F15-2 - fixed - The publish doc comment now describes immediate cut and dropping the queued frames.
- F16-1 - fixed - The timer branch returns EOF after an in-flight liveness check if the registration was cut or its deadline elapsed.
- F16-2 - fixed - The publish doc comment matches the immediate overflow cut and the retained no-drain assertion.

## Verdict: HOLD

Stage 5 can forward a malformed document that names a view mutation, and the required fresh-base state replay has yet to show 93/93.

### Blockers

- **F18-1** `eck/crates/crm-gateway/src/state.rs:619`, `eck/crates/crm-gateway/src/state.rs:365`, `eck/crates/crm-gateway/src/state.rs:558`, `eck/crates/crm-gateway/src/proxy.rs:335` - Stage 5’s fallback scanner can miss a view mutation name after an unterminated ordinary string and send the unreadable request through ordinary upstream routing, violating invariant 1. Verify: Extend the existing routing regression test to verify consistent malformed-string recovery across LF, CR and CRLF in single requests and batches. Require local named refusal and zero forwards or stale marks for recovered view names. Remedy: Treat CR and LF as recovery boundaries even after a backslash in an ordinary string. Keep block-string and comment handling separate.
- **F03-2** (prior, still-open) `eck/crates/crm-store/src/standalone.rs:1123` - A commit timeout or other ambiguous commit error is classified as `Fault`, causing a refusal with no memory swap and no frames even if the transaction actually committed; a crash or panic between commit and publication has the same lost-event window.
- **F10-1** (prior, fixed) `eck/crates/crm-gateway/src/stream.rs:473` - A queued metadata frame can enter the SSE response after its session expires or its registration is cut during an in-flight liveness check.
- **F11-1** (prior, fixed) `eck/crates/crm-gateway/src/stream.rs:485` - A stream can still emit a frame after its session is closed or expires when that transition occurs while the per-frame asynchronous liveness check is pending: `cut` is checked only before the await, the expiry deadline is no longer selected, and neither is rechecked before the frame is returned.
- **F14-1** (prior, fixed) `eck/crates/crm-gateway/src/state/write.rs:185` - Stage 4 validates a shared named fragment once per expansion path, so selection validation can take exponential synchronous work in the number of fragment definitions.

### Unproven scenarios

- Fresh-base replay at 93/93. The latest cited replay is 88/93 on the old base.
- Runtime behavior of the malformed-string recovery case and of the initial SSE chunks after cut or expiry. Both findings are from code inspection.
- The exact 24-to-25 boundary when the same fragment is reached at two depths. The recorded fixture covers a wide shared graph, deep inline nesting and a simple cycle.
- Browser and live-reference twin outcomes on the merged stage‑5 binary. The handoff carries those results from stage 4.
- Reference frame parity for child-filter values on a WORKSPACE view of an object the subscriber cannot read.
- A Moved retry that compares the discarded and winning server-generated IDs.
- Post-commit process or task death before publication, cross-process event delivery, and import/write overlap on a shared store.

### First-run checklist (observable)

- [ ] Record the commit, executable, bound port, listening PID and disposable store in the run log. Match the listener to the launched binary before sending any test writes.
- [ ] Observe named local refusals with zero upstream requests and zero stale marks for malformed single and batch documents whose view names follow broken strings. Observe ordinary routing for names confined to strings or comments.
- [ ] Observe a successful shared-fragment mutation with the expected stored row, then named refusals for cycles and over-depth selections with zero store calls, unchanged state and no frames.
- [ ] Observe EOF with zero further bytes after cut or expiry during paused metadata and timer liveness checks. Check the initial response chunks as well. An overflowed body must emit no queued frames while a healthy subscriber continues receiving them.
- [ ] Require four comparator `ok` lines with incompatible live target settings and an unusable output path. The hash-only control must print expected=true, and the reorder, duplicate and rename cases must each print expected=false.
- [ ] Before any mutating reference oracle, require the fresh-base replay to print `TOTAL requests 93, equal 93, refused 0, forwarded 0, different 0`.
- [ ] Require the recorded twin totals 564 / 358 / 126 / 80 / 0 with zero failed sign-ins. On the live run, observe 71/71 answer, state and frame comparisons, an empty proofProblems array and zero leftovers. In the browser, observe all 12 gestures, all 13 stock mutations served and second-session updates without reload.
- [ ] Observe one winner per contended revision and contiguous event sequences. For an injected lost acknowledgement, observe the matching mark change ID, one success response and one announcement. For an unreadable mark, observe explicit Unknown and workspace stream closure.
