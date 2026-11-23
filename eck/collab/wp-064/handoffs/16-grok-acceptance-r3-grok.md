# Handoff 16 - Grok (grok): acceptance-r3-grok

Date: 2026-11-23 10:36 local. Author: Grok (grok) (model grok-4.7, effort high), grok-cli 1.0.77.
Reviewer: grok :: grok-4.7 [grok] (provider from roster, model from roster; engine grok (C:\Users\Dmytro\.grok\bin\grok.exe); provider fingerprint 8c4f8ce6de16; harness grok-cli 1.0.77).
Preflight: ok: signed in (~/.grok/auth.json) - subscription (grok.com oauth).
Effort: high sent (requested high, mapping grok-v1, by caps-v1: engine:grok, any model; not confirmed by the provider). Consultation id: be084965-83b5-4b82-a818-c0a4b3e7ebf3.
Invocation: `codex-consult.ps1` (mode: new, sandbox: read-only, purpose: acceptance). Argv: `grok --prompt-file C:\Users\Dmytro\AppData\Local\Temp\codex-consult-prompt-84939c792b9448008a2ef9686ef6395d.txt --output-format streaming-json -m grok-4.7 --reasoning-effort high --disable-web-search --tools read_file,list_dir,grep --disallowed-tools use_tool,search_tool,write,run_terminal_command --permission-mode dontAsk --no-subagents` (prompt from a file: --prompt-file).
Parent thread: (none - new thread). Result thread: `01a207b8-26f6-7613-8a39-03a73c505c69` (source: events).
Brief: `eck/collab/wp-064/handoffs/13-fable-acceptance-round3.md` (sha256 f994135573f4). Reviewed: 83a896c3fa, base 83a896c3fa74020b640477d95e18bcfd6e7733d4, tree sha256 bde72187d7ee, 0 changed files.
Bridge outcome: usable reply. Wall time: 721.2 s. Tokens: in 432009 (cached 2384640), out 42750, reasoning 34165.
Engine turns: 1 (each one a SuperGrok subscription prompt).
Warnings: routing: no lab known for #16 grok :: grok-4.7 [grok] (its model id has no known vendor prefix) - it counts as a lab of its own; give its roster entry a "lab".
Timeout: 3600 s (the default of purpose acceptance); continuation after a timeout kill: up to 900 s. Range: `13c6b51043^1..13c6b51043` - the range changes 8 files, 488 lines (464 insertions, 24 deletions).
Verdict: ACCEPT - Stage 4 closes every round-2 blocker in code and tests; the leftovers are one empty keepalive that can slip out during an in-flight timer check and a stale comment, and neither serves a view write or a metadata frame. Findings: 0 blocker, 0 major, 1 minor, 1 note (F16-1..F16-2, tracked in `findings.json`). Structured reply (prompt-only transport): `handoffs/16-grok-acceptance-r3-grok.reply.json`.
Raw event stream: `handoffs/16-grok-acceptance-r3-grok.events.jsonl`.
Verbatim reply follows.

---

# WP-064 acceptance round 3

**ACCEPT.** Stage 4 closes the round-2 blockers. No new blocker or major. The 88-of-93 state replay is a follow-up, not a hold.

## Q1

- **F09-1 — resolved.** A directive on a variable definition does not parse, so it was never served. Stage 4 refuses that class by name in both modes and does not forward it (`state.rs` 364-377; batch path 556-558). `routing.rs` 499 covers the directive, a broken `destroyView`, and `deleteView`, with and without an upstream: not forwarded, stale marks stay 0.
- **F09-2 — resolved as decided.** `CommitFault` stays in the store (`standalone.rs` 65, 310). It is one-shot, empty by default, and set only by tests. All four round-2 reviews and the supervisor left it in.
- **F10-1 — resolved.** After a dequeued frame's liveness future returns, `stream.rs` 489-498 loads the cut flag again and compares `until` with `Instant::now()` before the frame is yielded. `identity.rs` 448-459 takes the clock after the session lookup. The paused-future tests are at `stream.rs` 979 and 1009.
- **F10-2 — resolved.** `validate_selection` (`write.rs` 185-189, 388-498) runs after the recorded-shape gate and before the attempt loop. A composite without a selection, a scalar or enum with one, an unknown field, a fragment that cannot apply or does not exist, a cycle, and an alias, argument, or directive below the root are refused by name. No store call. Ten documents in `view_writes.rs` 1207.
- **F10-3 — resolved.** `compareSnapshots` (`view-live-twin.mjs` 304-318) masks only `collectionHashes[].hash` on `FindMinimalMetadata`, then requires `JSON.stringify` equality, so order and duplicates count. The path diff is report-only. `--self-check` (320-340) runs the hash-only control, the reorder, the duplicate row, and a renamed collection.
- **F10-4 — resolved.** `publish` (`stream.rs` 264-270) removes the registration and sets `cut` when a send does not fit. The receiver drops a dequeued frame when `cut` is set (472-474 and 489-498) and does not drain the queue. The overflow test (752-790) expects the slow body to end with nothing further.
- **F11-1 — resolved.** Same recheck as F10-1. A dequeued frame whose `alive` future is in flight while `close_session` runs, or the deadline passes, now ends the body without that frame. An empty keepalive is a separate smaller gap (finding 1), not this metadata frame.

## Q2

**Selection check.** No stock view document is refused by the new rule, and the invalid shapes from F10-2 are not served. The stock operations (`view-writes-lib.mjs` 62-80) select `...ViewFragment` or `...ViewFieldFragment` and `__typename`, with no alias, argument, or directive below the root. `View` and its children are objects, enums, scalars, or lists of those objects (`metadata.graphql` 6257-6294). The only interface in that schema is `BillingProductDTO`, which those selections never touch. Lists are unwrapped (`write.rs` 396-398) and the element type is checked, which is what `viewFields: [ViewField!]!` needs. `__typename` is allowed with no selection of its own (443-447). Fragments must exist, must apply, and are walked, including a cycle refusal (455-480). An abstract type is refused outright (418-422); that does not hit these documents. The recorded twin and the browser run are what show the stock documents still pass; this review did not re-run them.

**Unparseable-document rule.** A view-mutation name is taken from any identifier in the text, including inside a string or a comment (`state.rs` 581-599). That is the specified fail-closed scan. A document that parses is classified from the AST, not from this scan. An unparseable document that does not contain such a name is still forwarded only when an upstream exists, and with no stale mark (364-368, `routing.rs` 518-525). With no upstream, `forward` refuses and does not mark (`proxy.rs` 413-415). Nothing in that path writes the mark or the view.

**Stream recheck.** The dequeued-frame branch does not drop a frame for a session that is still live: cut and the deadline are tested only after `alive` returns true. There is no spin; the loop waits on the deadline, the channel, or the keepalive timer. The deadline comparison is `Instant::now() >= until`, the same instant `sleep_until` uses. The timer branch (504-519) does not repeat those checks, so one comment or empty `next` can still leave (finding 1). It carries no view rows.

**Cut on overflow.** Queued metadata is not sent after overflow. The doc comment on `publish` (235-238) still says the queue is drained (finding 2). The code and the inline comment at 264 match the new decision.

## Q3

Not a hold. `state.md` records that the five mismatches are `collectionHashes` tokens the stage 3 and stage 4 runs moved on the reference, and that 93 is expected again on the base WP-070 imports. Stage 4 did not change import or replay. Accept this package, and close 93 when that base exists.

## Verdict

**ACCEPT**, with the two follow-ups below. Blockers: none. The crash between commit and publication, and two processes on one store, stay the recorded limits (invariant 6). They are not stage-4 regressions.

## Not read

No `git diff` (the shell is disabled here). Reports under `keep-wp064d` were not opened. Corpus jsonl bodies were not read past the fragment prefix. Tests were not executed.


---

### Findings

- **F16-1** [minor] `eck/crates/crm-gateway/src/stream.rs:504` - The keepalive branch of a stream awaits liveness and then emits an SSE comment or an empty next without looking at the cut flag or the deadline again, so one empty heartbeat can leave after the session was cut, the stream overflowed, or the deadline passed during that await. Trigger: The keepalive timer wins the select, alive() is in flight, and close_session, close_workspace, publish overflow, or the expiry instant happens before that future returns true. Evidence: read-code: The recv arm rechecks cut and until after alive() (489-498). The sleep_until(due) arm (504-519) returns only when alive() is false, then sends a comment or an empty next with no second cut or deadline check.; read-code: Overflow sets cut and drops the sender, but does not cancel an alive() future that has already started on the timer arm.; inferred: The timer payload is a comment or metadataEvents: [], so the leaked chunk is not a view-row frame. The next loop iteration sees cut at line 472 and ends. Verify: Add a stream test that consumes the handshake, pauses alive on the keepalive arm, calls close_session (and, separately, lets until pass), releases alive with true, and asserts the next body chunk is None. Remedy: After the keepalive alive() await, repeat the cut and until checks from the dequeued-frame arm and return None when either has tripped.
- **F16-2** [note] `eck/crates/crm-gateway/src/stream.rs:237` - The doc comment on Streams::publish still says an overflowed stream ends only after the frames it had queued are sent, which is the behavior stage 4 replaced. Trigger: A reader follows the function comment rather than the inline comment at line 264 or the overflow test. Evidence: read-code: Lines 235-238 say the response ends once what it has queued is sent. Lines 264-270 remove the registration, set cut, and do not drain. The overflow test at 784-790 expects the body to end with nothing more. Verify: Read the doc comment against publish's closing loop and the assertion in a_stream_whose_channel_is_full_is_closed_and_the_others_go_on. Remedy: Change the doc comment so an overflowed stream is cut at once and queued frames are not sent.

### Prior findings

- F02-3 - fixed - Any commit error, conflict included, re-reads the mark; a matching change id returns Ok so the gateway swaps and publishes (standalone.rs 349-394, 1239-1244).
- F02-4 - fixed - view_caller() runs inside the attempt loop after the writer lock (write.rs 191-198).
- F02-6 - fixed - Workspace delivery with no object filter matches the recorded reference: doc 14 rule 17, a restricted subscriber got the same WORKSPACE view frames as Admin.
- F02-8 - fixed - Guard::drop removes a registration only when the serial matches (stream.rs 340-349).
- F02-9 - fixed - Writes refuse a view whose workspaceId is not the caller's (apply.rs 163). Import refuses mixed workspace ids (viewimport.rs 314). Binding the import to a caller workspace was decided off: the key's workspace is the import.
- F02-11 - fixed - Duplicate collection names fail import (viewimport.rs 72) and control decode (state.rs 450-454).
- F02-12 - fixed - Format 2 with no control, or with row counts that disagree with the mark, fails startup by name (state.rs 367-396).
- F03-2 - still-open - A returned commit error is reconciled by change id. A crash or panic after the durable commit and before swap/publish still loses the live announcement; invariant 6 records that and stage 4 did not change it.
- F03-4 - fixed - Same observation as F02-6: the reference sends those frames to the object-restricted subscriber, and the gateway stays workspace-scoped.
- F03-5 - still-open - Eight in-process writers on one store are tested (crm-store/tests/state.rs 732). Two gateway processes and a real non-injected lost acknowledgement are not.
- F03-6 - fixed - ingest_rest rejects a non-object row, a missing string id, and a duplicate id before the row is kept (norm.rs 193-214). The importer calls it.
- F04-2 - still-open - The returned-Fault-without-reconcile half is fixed by the mark re-read. Process death between commit and publication is still the recorded gap, not a stage-4 regression.
- F04-3 - fixed - many_writers_on_one_mark_one_winner_per_revision spawns eight concurrent write_state_change calls per revision and requires one Ok, the rest Moved, contiguous seq.
- F04-4 - fixed - Current mutations do not remove and put the same id: destroy only removes (apply.rs 1206-1212); put replaces an earlier put. apply_effects would still mint a new ord if a future effect did both.
- F04-5 - fixed - a_create_view_whose_state_moved_is_made_again_once (view_writes.rs 1015) asserts the answer id, the stored row, one announcement, and a single retry commit. The id is the one the client sent.
- F05-2 - fixed - A non-conflict commit error is reconciled inside the store; if the change id is on the mark the gateway sees Ok and publishes.
- F10-1 - fixed - Cut and the deadline are rechecked after the dequeued frame's liveness future; the clock is taken after the session lookup. The empty keepalive residual is finding 1, not this metadata frame.
- F10-2 - fixed - Response selection is validated against the schema before any rule or store call, with ten refusing documents.
- F10-3 - fixed - The final proof compares masked FindMinimalMetadata documents as whole JSON, and --self-check includes the reorder and duplicate fixtures.
- F10-4 - fixed - Overflow sets cut immediately and the response does not emit queued metadata afterwards.
- F11-1 - fixed - Same recheck as F10-1 for a frame dequeued while alive() is in flight. Finding 1 is the timer arm only.

## Verdict: ACCEPT

Stage 4 closes every round-2 blocker in code and tests; the leftovers are one empty keepalive that can slip out during an in-flight timer check and a stale comment, and neither serves a view write or a metadata frame.

### Blockers

- **F03-2** (prior, still-open) `eck/crates/crm-store/src/standalone.rs:1123` - A commit timeout or other ambiguous commit error is classified as `Fault`, causing a refusal with no memory swap and no frames even if the transaction actually committed; a crash or panic between commit and publication has the same lost-event window.
- **F10-1** (prior, fixed) `eck/crates/crm-gateway/src/stream.rs:473` - A queued metadata frame can enter the SSE response after its session expires or its registration is cut during an in-flight liveness check.
- **F10-2** (prior, fixed) `eck/crates/crm-gateway/src/state/write.rs:175` - The observed-document gate and response projector can commit a mutation whose GraphQL selection fails validation.
- **F11-1** (prior, fixed) `eck/crates/crm-gateway/src/stream.rs:485` - A stream can still emit a frame after its session is closed or expires when that transition occurs while the per-frame asynchronous liveness check is pending: `cut` is checked only before the await, the expiry deadline is no longer selected, and neither is rechecked before the frame is returned.
- **F14-1** (prior, not-checked) `eck/crates/crm-gateway/src/state/write.rs:185` - Stage 4 validates a shared named fragment once per expansion path, so selection validation can take exponential synchronous work in the number of fragment definitions.

### Unproven scenarios

- The stage-4 test suite, twin, browser run, and live twin were not executed in this review; the reported counts are taken from the stage-4 note.
- State replay returning 93 of 93 on the fresh base is not shown.
- A keepalive already inside alive() when the stream is cut or expires has no test.
- Two gateway processes writing one store, and a real (non-injected) lost commit acknowledgement, were not exercised.
- Process or task death between a durable commit and swap/publish remains the recorded publication gap.

### First-run checklist (observable)

- [ ] node eck/corpus/tools/view-live-twin.mjs --self-check prints four lines: only the hash tokens moved has expected=true; the reorder, the duplicated view row, and the renamed collection have expected=false; the process exits 0.
- [ ] cargo test -p crm-gateway --test view_writes a_selection_the_schema_does_not_allow_is_refused_before_the_rule passes: ten refusals with code eck_unsupported, store calls (0, 0), and the view name still All things.
- [ ] cargo test -p crm-gateway --test routing an_unparsable_document_that_names_a_view_mutation_is_refused_by_name passes in both upstream modes: the three view documents are refused, from_upstream is false, stale marks stay 0; the broken trackAnalytics document is forwarded only when an upstream is configured, still with stale marks 0.
- [ ] cargo test -p crm-gateway --lib a_cut_during_the_liveness_check_ends_the_stream_without_the_frame a_deadline_passed_during_the_liveness_check_ends_the_stream_without_the_frame a_stream_whose_channel_is_full_is_closed_and_the_others_go_on passes: both liveness tests end the body without the frame, and the overflowed body ends without a queued metadata frame.
- [ ] The live twin exits 0 with proofProblems empty, and the before/after FindMinimalMetadata reads are equal once collectionHashes hash values are masked.
- [ ] On a gateway with no upstream, updateView with no selection set and updateView with a sub-selection on the scalar name are each refused by name, the stored view name is unchanged, a directive on a variable definition is refused and not forwarded, and the log shows 0 stale marks.
