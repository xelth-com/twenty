# Handoff 20 - Codex: acceptance-r5-openai

Date: 2026-11-24 09:17 local. Author: Codex (model gpt-6.2-sol, effort high), Codex CLI 0.169.0.
Reviewer: openai :: gpt-6.2-sol (provider from roster, model from roster; endpoint (default), wire_api: (default); provider fingerprint 56d97b6ece36; harness codex-cli 0.169.0).
Preflight: ok: Logged in using ChatGPT.
Effort: high sent (requested high, mapping openai, by caps-v1: builtin:openai, any model; not confirmed by the provider). Consultation id: 92af8e72-9ce7-4497-b12f-ceda05e3bbc9.
Invocation: `codex-consult.ps1` (mode: new, sandbox: read-only, purpose: acceptance). Argv: `codex exec --sandbox read-only --color never --json -m gpt-6.2-sol -c features.multi_agent=false -c agents.enabled=false -c model_reasoning_effort="high" -c model_provider="openai" -o C:\Users\Dmytro\AppData\Local\Temp\codex-consult-last-44e1ea73bf6942afa79779df1766ce29.md --output-schema C:\Users\Dmytro\.codex\c3\schemas\consult-reply.v1.json -` (prompt on stdin).
Parent thread: (none - new thread). Result thread: `01a20c99-c690-7991-838f-81a8a747de01` (source: events).
Brief: `eck/collab/wp-064/handoffs/19-fable-acceptance-round5.md` (sha256 ff2a4938e2c6). Reviewed: a46b97270e, base a46b97270e1b79f859eec68155610a7e5ccebaa5, tree sha256 5f2e876ac27f, 0 changed files.
Bridge outcome: usable reply. Wall time: 499.9 s. Tokens: in 1208937 (cached 1093760), out 12593, reasoning 2829.
Quota (rollout): 5h 4% until 14:09; wk 55% until Nov 29; this run 1208937 input tokens (1093760 cached) in 18 calls, max 112847 per call of 475000; sub-agents 0; sub-agents off (features.multi_agent=false, agents.enabled=false); budget 90 % of the 5-hour window.
Warnings: routing: no lab known for #16 grok :: grok-4.7 [grok] (its model id has no known vendor prefix) - it counts as a lab of its own; give its roster entry a "lab".
Timeout: 3600 s (the default of purpose acceptance); continuation after a timeout kill: up to 900 s. Range: `13c6b51043^1..03911f10f3` - the range changes 24 files, 5973 lines (5894 insertions, 79 deletions).
Verdict: ACCEPT - The three stage 6 fixes resolve their reported triggers, the fresh-base replay meets the round-4 evidence gate, and the remaining findings do not block acceptance of the supported single-process deployment. Findings: 0 blocker, 0 major, 2 minor, 0 note (F20-1..F20-2, tracked in `findings.json`). Structured reply: `handoffs/20-codex-acceptance-r5-openai.reply.json`.
Raw event stream: `handoffs/20-codex-acceptance-r5-openai.events.jsonl`.
Verbatim reply follows.

---

### Q1. Prior findings

- **F18-1 resolved.** The fallback scanner recovers at LF, CR and CRLF after a backslash in an unterminated ordinary string. Single requests and unreadable batch members use the same scanner. The configured-upstream fixture checks for zero forwards and zero stale marks. `state.rs:365,558,618–622`, `tests/routing.rs:594–625`.
- **F18-2 resolved for the reported cut and expiry cases.** The body checks both before either opening chunk. The two tests cover the transition before the first chunk and between the opening chunks. `stream.rs:462–475,1112–1167`. Finding #2 covers a separate, older registration race.
- **F14-3 resolved.** The self-check exits before loading `perm-lib.mjs`, parsing live target URLs or creating the output directory. I observed four `ok` lines and exit 0 with conflicting live settings and an existing file as `--out`. A normal invocation with the same conflicting settings exited 1 at the library guard. `view-live-twin.mjs:74–111`.

The remaining partial findings are the importer's workspace check (`viewimport.rs:315`), process or task death after durability and before publication (`state/write.rs:303–307`), restricted-subscriber parity for child-filter values (`stream.rs:244–252`), and the generated-ID retry fixture (`tests/view_writes.rs:1050–1058`). The individual dispositions are in `prior_findings`. The earlier variable-directive refusal, selection validation and fragment bound remain in place. `tests/routing.rs:499`, `state/write.rs:193–199,470–535`.

### Q2. Stage 6 regressions

I found one new test defect. The no-upstream batch assertion accepts the generic `eck_unsupported` response even if the scanner misses the view name. The configured-upstream case would catch that miss by observing a forward or stale mark. The single-request case also checks the more specific parse diagnostic. See finding #1.

I found no new runtime regression in the scanner or stream startup. An unterminated block string keeps its contents through EOF, a comment stops at CR or LF, and Unicode escapes within an ordinary string do not become delimiters or field names. A live, uncut stream still takes both opening steps. The separate sign-out race in finding #2 can emit only the empty opening chunks. The metadata and keepalive branches consult liveness before yielding.

### Q3. Evidence gate and verdict

**The round-4 evidence gate is met.** The supervisor recorded **93 equal, 0 refused, 0 forwarded, 0 different** on the freshly imported WP-070 base with merged stage 5 (`08038b9b9c`), before another reference write. Five `FindMinimalMetadata.views` lists covering 395 rows were compared by ID under the replay's documented order rule. The replay can exit 0 with refusals or forwards, so all four counts matter. `eck/collab/wp-064/state.md:94–100`, `native-state-replay.mjs:92–122,162`.

**ACCEPT. No in-scope blocker remains.** Stage 6 leaves the recorded state-read route and replay comparator unchanged. Its recorded gateway twin remained **564 / 358 / 126 / 80 / 0**. I carried forward the stage-4 browser and live-reference runs and the stage-5 replay. The raw logs are outside the repository. I reviewed the stage-6 hunks and targeted earlier code, test and handoff excerpts. The full ledgers, event traces, corpus, schema and unrelated documentation hunks were outside this reading pass. My execution was limited to the offline self-checks, the guarded CLI invocation and Git checks.

## Requested checks

- **RC1** — `eck/`, workspace-write, one routing fixture. Strengthen and run `cargo test -p crm-gateway --test routing a_backslash_before_a_line_end_does_not_hide_the_next_line`. Require `updateView` in every single and batch diagnostic alongside zero forwards and stale marks. See finding #1.
- **RC2** — `eck/`, workspace-write, one gateway integration fixture. Pause a subscription after authentication and before registration, finish sign-out, then resume subscription setup. Verify whether its first body poll reaches EOF without emitting an opening chunk. See finding #2.

---

### Findings

- **F20-1** [minor] `eck/crates/crm-gateway/tests/routing.rs:619`, `eck/crates/crm-gateway/tests/routing.rs:299`, `eck/crates/crm-gateway/src/state.rs:340`, `eck/crates/crm-gateway/src/state.rs:293` - The new no-upstream batch assertion does not establish that the scanner recognized the view mutation. Both the intended view-specific refusal and the generic refusal for an unreadable batch satisfy the asserted error code. Trigger: The scanner misses the view name in an unreadable batch member while no upstream is configured. Evidence: read-code: The batch assertion checks the shared eck_unsupported code, zero forwards and zero stale marks. It does not inspect the message.; read-code: The view-specific batch refusal names the mutation. A scanner miss reaches the ordinary unreadable-batch refusal, which also returns locally without writing a stale mark when no upstream is configured. Verify: Run the strengthened fixture requiring the batch diagnostic to name updateView in both modes for all three line endings. Remedy: Assert that each batch response names updateView and identifies the batch as containing a view mutation.
- **F20-2** [minor] `eck/crates/crm-gateway/src/identity.rs:583`, `eck/crates/crm-gateway/src/identity/ops.rs:521`, `eck/crates/crm-gateway/src/stream.rs:219`, `eck/crates/crm-gateway/src/startup.rs:462`, `eck/crates/crm-gateway/src/stream.rs:465` - A subscription authenticated before sign-out can emit the opening comment and empty next if it registers after sign-out has already cut the session's existing streams. This predates stage 6 and is a separate exception to invariant 5. Trigger: Sign-out revokes an unexpired session and completes the registry sweep between a subscription's authentication and stream registration. Evidence: read-code: Sign-out revokes the session and cuts entries that are present when the registry is swept.; read-code: Subscription setup registers using the authenticated session snapshot. Both opening steps consult the new registration's cut flag and the deadline, while the first identity-store liveness check occurs in the live step.; inferred: A late registration can have an unset cut flag and an unelapsed deadline even though the session was already revoked. Verify: Use a barrier to complete sign-out after subscription authentication and before registration, then poll the opening body. Remedy: Revalidate session liveness after registering and before yielding the opening comment, then recheck cut and expiry after that await.

### Prior findings

- F02-3 - fixed - In the embedded deployment, every returned commit error is reconciled under the store lock. A matching change ID means success, an unreadable mark means Unknown, and a conflict phrase alone cannot initiate a retry without the mark check. The phrase remains a classifier input.
- F02-4 - fixed - Each attempt acquires the writer lock and recomputes permissions before reading its base state. The retained Moved fixture revokes VIEWS between attempts.
- F02-6 - fixed - Reference rule 17 records identical whole create, rename and destroy frames for Admin and a same-workspace subscriber denied reads of the edited object's records.
- F02-8 - fixed - The drop guard compares registration serials. The ID-reuse fixture drops the old guard and checks that the replacement still gets the next frame.
- F02-9 - still-open - Partial. The write guard refuses explicit foreign workspace IDs and the importer refuses mixed workspace IDs. A uniformly foreign snapshot cannot be checked against an independent expected workspace under the accepted import-key contract.
- F02-11 - fixed - Snapshot import and stored-control decoding both reject duplicate collection names.
- F02-12 - fixed - Format-2 decoding rejects missing control and counts view rows, entities and roots against the mark.
- F03-2 - still-open - Partial. Returned commit errors reconcile by change ID, while process or task death after durability and before publication remains a documented limitation.
- F03-4 - still-open - Partial. The restricted subscriber received identical view lifecycle frames. The reference observation did not include a child-filter mutation carrying an operand value.
- F03-5 - fixed - The supported embedded mode has concurrent store and gateway writer fixtures and injected commit outcomes. A two-process shared-store deployment remains outside the supported mode.
- F03-6 - fixed - ingest_rest rejects missing or non-string IDs and duplicates across accumulated rows. The importer propagates the error before replacing state.
- F04-2 - still-open - Partial. A readable matching mark reconciles an acknowledgement error. Death before publication still loses the live announcement, and explicit Unknown when a mark reread fails provides no general client-retry deduplication.
- F04-3 - fixed - The real embedded-store fixture runs eight concurrent callers per revision for five rounds and requires one winner, Moved losers and contiguous event sequences.
- F04-4 - fixed - Supported destructive rules remove rows, and a regroup creates groups with fresh IDs. A retained fixture checks recorded effects for overlap. The lower-level synthetic overlapping effect retains the original order and absent-key limitation.
- F04-5 - still-open - Partial. A retried create is now tested for one stored row and one announcement. The fixture supplies an explicit ID and leaves discarded versus winning generated IDs untested.
- F05-2 - fixed - A returned commit error with a matching durable mark is answered and announced once. A failed mark reread returns explicit Unknown and cuts workspace streams.
- F10-1 - fixed - The metadata branch rechecks cut and the monotonic deadline after liveness. The barrier fixtures cover both transitions.
- F10-3 - fixed - The final live proof compares whole masked documents, preserving array order and multiplicity. A mismatch beyond hash values is a proof problem that forces nonzero exit.
- F10-4 - fixed - Overflow sets the evicted registration's cut flag immediately. The overflow test requires EOF without its queued frames while the healthy subscriber continues.
- F11-1 - fixed - Both asynchronous live branches recheck cut and deadline before yielding. The identity check samples time after the store lookup.
- F14-2 - fixed - Single requests and unreadable batch members share a fallback that skips ordinary strings, block strings and comments. The separate line-ending recovery case is fixed in stage 6.
- F14-3 - fixed - I ran the self-check with conflicting live settings and an existing file for --out. All four fixtures passed. The normal invocation still failed at the live library guard.
- F15-1 - fixed - The timer arm checks cut and expiry after the liveness await. The keepalive barrier tests require EOF for either event.
- F15-2 - fixed - The publish comment states that overflow cuts immediately and drops queued frames.
- F16-1 - fixed - The timer's post-await check precedes both heartbeat payloads and observes the same cut flag used by session closure, workspace closure and overflow.
- F16-2 - fixed - The publish comment matches the immediate-cut implementation and overflow fixture.
- F18-1 - fixed - A backslash before LF or CR no longer skips the ordinary-string recovery boundary. The regression covers LF, CR and CRLF in single and batch requests in both upstream configurations, with the assertion gap in finding #1.
- F18-2 - fixed - Cut and elapsed deadline are checked before each opening chunk. Four regression scenarios cover the cut or expiry before the first chunk and between chunks.

## Verdict: ACCEPT

The three stage 6 fixes resolve their reported triggers, the fresh-base replay meets the round-4 evidence gate, and the remaining findings do not block acceptance of the supported single-process deployment.

### Blockers

- **F03-2** (prior, still-open) `eck/crates/crm-store/src/standalone.rs:1123` - A commit timeout or other ambiguous commit error is classified as `Fault`, causing a refusal with no memory swap and no frames even if the transaction actually committed; a crash or panic between commit and publication has the same lost-event window.
- **F10-1** (prior, fixed) `eck/crates/crm-gateway/src/stream.rs:473` - A queued metadata frame can enter the SSE response after its session expires or its registration is cut during an in-flight liveness check.
- **F11-1** (prior, fixed) `eck/crates/crm-gateway/src/stream.rs:485` - A stream can still emit a frame after its session is closed or expires when that transition occurs while the per-frame asynchronous liveness check is pending: `cut` is checked only before the await, the expiry deadline is no longer selected, and neither is rechecked before the frame is returned.
- **F18-1** (prior, fixed) `eck/crates/crm-gateway/src/state.rs:619` - Stage 5’s fallback scanner can miss a view mutation name after an unterminated ordinary string and send the unreadable request through ordinary upstream routing, violating invariant 1.

### Unproven scenarios

- The 93-case replay was recorded on merged stage 5. The browser and live-reference twin were recorded on stage 4. Equivalent runs on the merged stage-6 executable and the underlying off-repository logs were not independently verified.
- An actual identity-store failure while checking a stream's liveness, and a sign-out between subscription authentication and registration.
- Process or task death after durable commit and before publication, client retry deduplication after Unknown, and the deferred shared-store scenarios of cross-process publication and overlapping import and write.
- Reference frame and visibility parity for a child-filter value on a WORKSPACE view of an object denied to the subscriber.
- A Moved retry comparing the first attempt's generated create ID with the winning response, stored row and event ID.
- Verification of an independently expected workspace for a uniformly foreign import.

### First-run checklist (observable)

- [ ] Record the tested commit, executable, listening PID and port, disposable store and import revision. Match the listener to the launched binary before sending writes.
- [ ] Before any reference mutation, require the fresh-base replay line to print TOTAL requests 93, equal 93, refused 0, forwarded 0, different 0. Keep the per-operation counts and set-comparison summary with the run log.
- [ ] Observe updateView in the local refusal for each LF, CR and CRLF case, in single requests and batches, with zero forwards and stale marks for those cases. Confirm that mentions confined to ordinary strings, block strings and comments take ordinary routing, and that a recorded write and native read still succeed.
- [ ] Observe the opening comment and empty next on a healthy stream. Require EOF with zero further bytes after cut or expiry before each opening chunk and during paused metadata and timer liveness checks. An overflowed stream must drop its queue while the healthy peer continues.
- [ ] Require four self-check lines with expected values true, false, false and false under conflicting live settings and an unusable output path. Confirm the output path is unchanged and the ordinary invocation still trips the library guard.
- [ ] For write reconciliation, observe one revision advance and one event batch for a landed change even with a lost acknowledgement. A confirmed abort must leave the rows and event sequence unchanged. An unreadable mark must yield explicit Unknown, close workspace streams and cause the next read to reload. Under contention, require one winner per revision and contiguous event sequences.
- [ ] Require the recorded gateway twin counts of 564 total, 358 equal, 126 named refusals, 80 not compared and zero differences. On a live-reference run, require 71 of 71 equal answers, reads, hash changes and frames, no proof problems, zero leftovers and only permitted hash changes in the before-and-after proof. On the browser run require all 12 gesture checks, both sessions and no reload.
