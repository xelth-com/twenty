# Handoff 12 - Grok (grok): acceptance-r2-grok

Date: 2026-11-23 04:11 local. Author: Grok (grok) (model grok-4.7, effort high), grok-cli 1.0.77.
Reviewer: grok :: grok-4.7 [grok] (provider from roster, model from roster; engine grok (C:\Users\Dmytro\.grok\bin\grok.exe); provider fingerprint 8c4f8ce6de16; harness grok-cli 1.0.77).
Preflight: ok: signed in (usable reply 0 min ago).
Effort: high sent (requested high, mapping grok-v1, by caps-v1: engine:grok, any model; not confirmed by the provider). Consultation id: 9830efad-9c6c-405e-91fc-5eed35bfe447.
Invocation: `codex-consult.ps1` (mode: new, sandbox: read-only, purpose: acceptance). Argv: `grok --prompt-file C:\Users\Dmytro\AppData\Local\Temp\codex-consult-prompt-5058506cd7f247c58683eaf6407ae4b7.txt --output-format streaming-json -m grok-4.7 --reasoning-effort high --disable-web-search --tools read_file,list_dir,grep --disallowed-tools use_tool,search_tool,write,run_terminal_command --permission-mode dontAsk --no-subagents` (prompt from a file: --prompt-file).
Parent thread: (none - new thread). Result thread: `01a20655-ca20-7ec2-bb29-7d00e8445b76` (source: events).
Brief: `eck/collab/wp-064/handoffs/06-fable-acceptance-round2.md` (sha256 5501624a5dff). Reviewed: 0f96001625, base 0f96001625bbc5c9b61ff219b37ff70ba0f61097, tree sha256 bf90b2e2e1a9, 0 changed files.
Bridge outcome: usable reply. Wall time: 855 s. Tokens: in 218215 (cached 2751744), out 39628, reasoning 31163.
Engine turns: 1 (each one a SuperGrok subscription prompt).
Warnings: ACCEPT with 3 unchecked prior blocker(s) (F10-1, F10-2, F11-1)..
Timeout: 3600 s (the default of purpose acceptance); continuation after a timeout kill: up to 900 s. Range: `2982118be8^1..2982118be8` - the range changes 37 files, 4166 lines (4004 insertions, 162 deletions).
Verdict: ACCEPT - Stage 3 closes the round-1 serve-or-refuse, document-shape, and living-process commit-reconciliation blockers, and the two items left unbuilt are unreachable while one process holds the embedded store. Findings: none. Structured reply (prompt-only transport): `handoffs/12-grok-acceptance-r2-grok.reply.json`.
Raw event stream: `handoffs/12-grok-acceptance-r2-grok.events.jsonl`.
Verbatim reply follows.

---

# WP-064 acceptance round 2

**ACCEPT**, with the follow-ups already recorded as invariant 6. The three round-1 findings are resolved. The new lock, reconcile, document check, and stream cuts do not add a blocker.

## Q1

**F05-1 resolved.** Roots are walked through named and inline fragments (`root_field_names`, `state.rs` 512-538). A view mutation among them goes to `view_write` and is never forwarded (`state.rs` 371-392). A fragment at the operation root is refused by name before identity and before any store call (`write.rs` 134-138).

**F05-2 resolved** while the process stays up. Every commit error, including a typed conflict, re-reads the mark under the store lock (`standalone.rs` 1226-1244, `reconcile` 353-393). The change id in the mark means landed, then swap and publish. The mark still at the expected generation and revision means nothing landed (`Fault`, or `Moved` when the commit said conflict). An unreadable mark is `Unknown`: the answer says so, memory is dropped, and the workspace streams are closed (`write.rs` 291-297, 329-333). A crash after commit and before publish remains invariant 6.

**F05-3 resolved.** With `Upstream::None`, `forward_marked` refuses by name before `stale` (`state.rs` 293-306). A JSON array that contains a view mutation is refused whole (`state.rs` 340-347). Any other batch, and a body that is not one JSON object, takes the same no-upstream refusal (`state.rs` 349-353). The proxy passes `Upstream::None` when `Extras::no_upstream` is set (`proxy.rs` 267-270) and refuses a leftover `Forward` (`proxy.rs` 413-415).

Groups A-L of the other round-1 findings match this reading: recorded document shape, caller recomputed on each attempt, stream serial and session cut, workspace guard, live-twin exit, fail-closed import and reload. Group M (F02-5, F03-3) was not built.

## Q2

No new blocker.

**Lock.** `writing` is taken with `lock_owned` at each attempt (`write.rs` 185). Refusals before `spawn` drop that guard. The commit task moves it and holds it through swap and publish (`write.rs` 283-302). The parent awaits the task; cancelling the request does not abort it. There is no second take of `writing` on that task, and no cycle with `loaded` or `apply_lock` (the store lock ends before `swap`). A rule refusal, a projection failure, and a `Fault` after "nothing landed" do not swap.

**Reconcile.** Landed versus not is the change id plus the expected generation and revision, written in the same statement as the rows (`standalone.rs` 647-650). Ids are new uuids (`write.rs` 689). The branch where the mark has moved to some other change is not tested and cannot run while this process holds `apply_lock` across the commit and the re-read. A panic in the spawned task still returns a named refusal without that re-read (`write.rs` 304-309). That is the invariant 6 window, not a rule refusal that also commits.

**observed_document.** One mutation, one plain root field, variables equal in name, rendered type, and order, no default, each argument bound to the variable of its name (`write.rs` 456-583). Recorded `updateView` is `$id: String!`, `$input: UpdateViewInput!`, arguments `id`, `input` (`compat/view-rules.json` 81-96). The derivation fails a recording that has a directive, a default, an alias, or an unbound argument (`derive-view-rules.mjs` 72-74). The new tests refuse the shapes the reference rejects. A directive on a variable definition does not commit: `graphql-parser` 0.4.1 stores no directives on `VariableDefinition` (`grammar.rs` 142-156), so `route` returns `Forward` on the parse error (`state.rs` 363-364). With no upstream the proxy refuses and does not mark stale. With an upstream the reference rejects `@skip` on a variable definition at validation, so it does not apply the write. F09-1's "served and the row renamed" does not happen. The stock documents were not re-sent here; the notes say the browser run served all 13 frontend mutations.

**Streams.** A write frame is sent only after `cut` is clear and `alive` returns (`stream.rs` 468-487). Sign-out calls `close_session` (`main.rs` 150-152). `session_is_live` is false when the identity store cannot be read (`identity.rs` 448-461); that ends the stream on purpose. A session the store can still read is not cut. A guard removes a registration only when the serial matches (`stream.rs` 336-345).

## Q3

Acceptable as it stands. `CommitFault` and `inject_commit_fault` are `#[doc(hidden)]`, one-shot, and default to `None` (`standalone.rs` 63-82, 308-311). Call sites are the store test and one gateway test. No env and no route sets the seam. Compiling it out is optional hygiene, not a condition of acceptance.

## Q4

No. Invariant 6 is a follow-up: a process that dies between commit and publish loses the live frame, and the next read reloads; another process cannot open this embedded store (the recorded os error 33, not re-run here); an import overlapping a write belongs to a shared-store mode. Those are not reasons to hold this package.

## Not read

The shell is disabled, so there was no `git diff`. Beyond the stage-3 paths above, most corpus JSON, the body of `view-rules-lib.mjs`, `identity/ops.rs`, and the full text of the racing-writer tests were not read (their names and the reconcile test were). Tests and oracles were not executed.

---

### Findings

_(none)_

### Prior findings

- F02-1 - fixed - Fragments and batches that hold a view mutation are refused by name and never forwarded; with no upstream nothing is marked stale (state.rs 293-306, 340-392).
- F02-2 - fixed - observed_document serves only the recorded variable and argument shape and passes bound arguments (write.rs 456-583). A directive on a variable definition does not parse in graphql-parser 0.4.1, so it is not committed.
- F02-3 - fixed - Any commit error is reconciled from the mark. The retry phrase counts as a conflict only on the commit, and a landed change id returns Ok rather than a retry (standalone.rs 353-393, 1607-1622).
- F02-4 - fixed - view_caller runs inside the writing lock on every attempt (write.rs 185-190); native.rs 402 re-reads the role. Test the_caller_is_computed_again_for_every_attempt.
- F02-5 - still-open - Not built, by decision (state.md group M). Unreachable while one process holds the embedded store. Follow-up for a shared store, not a hold.
- F02-6 - fixed - Rule 17 records that a subscriber who cannot read the object still receives the WORKSPACE view events. publish sends every frame of the workspace (stream.rs 239-246). Raw reader/ files were not opened.
- F02-7 - fixed - close_session on sign-out, and a queued frame is dropped unless cut is clear and alive returns (stream.rs 468-487, identity.rs 448-461).
- F02-8 - fixed - Guard::drop removes the id only when the entry serial is its own (stream.rs 336-345).
- F02-9 - fixed - guard_write refuses a view whose workspaceId is not the caller's (apply.rs 164-172). The importer stops when view rows name two workspaces (viewimport.rs 314-328).
- F02-10 - fixed - proofProblems covers a missing baseline, a failed final read, a failed listing, and a non-hash diff, and it is part of the exit (view-live-twin.mjs 470-493, 713-744).
- F02-11 - fixed - A duplicate collection name fails import (viewimport.rs 70-73) and control_from_text (state.rs 450-453).
- F02-12 - fixed - Format 2 with no control record, or row counts that differ from the mark, fails the read (state.rs 365-396).
- F03-1 - fixed - Same route as F05-1: fragment roots are native and refused by name, not forwarded.
- F03-2 - fixed - A timeout or lost ack is reconciled from the mark. A crash between commit and publish remains invariant 6 (reads reload, the live frame is not replayed) and is not a hold.
- F03-3 - still-open - Not built. Same as F02-5: no same-process import runs between commit and publish while the gateway holds the store. Follow-up, not a hold.
- F03-4 - fixed - Settled by rule 17 and the existing workspace-wide publish. No object-read filter was added, because the reference sends the events.
- F03-5 - fixed - many_writers_on_one_mark and two_view_writes_at_once are real concurrent tests; CommitFault covers a lost ack. Two OS processes remain the shared-store follow-up.
- F03-6 - fixed - ingest_rest already refuses a non-string id and a duplicate id (norm.rs 200-213). Stage 3 did not need a second check.
- F04-1 - fixed - Same as F05-1 and F05-3: fragment and batch view mutations do not mark stale and are not forwarded.
- F04-2 - fixed - AfterCommit and ConflictAfterCommit return Ok when the mark holds the change id, so the gateway swaps, publishes, and does not create again. Process death remains invariant 6.
- F04-3 - fixed - crm-store/tests/state.rs many_writers_on_one_mark_one_winner_per_revision races eight writers per round.
- F04-4 - fixed - clauses.rs no_rule_removes_a_row_and_puts_it_again_in_one_write shows no recorded case emits it. The engine still skips a same-id removal if one appeared later (write.rs 672-678); the test is the guard.
- F04-5 - fixed - a_create_view_whose_state_moved_is_made_again_once and a_create_view_whose_commit_landed_and_said_conflict_is_answered_once cover a retried and a landed createView.
- F05-1 - fixed - Fragment roots enter view_write and are refused by name with no forward and no stale mark (state.rs 371-392, write.rs 134-138).
- F05-2 - fixed - Commit errors re-read the mark. A landed change is Ok; nothing landed is Fault or Moved; unreadable is Unknown (standalone.rs 1239-1244, 353-393).
- F05-3 - fixed - A non-object body and a batch with no view mutation are refused by name when no upstream is configured, before stale (state.rs 293-306, 340-353).
- F09-1 - fixed - Does not reproduce. graphql-parser 0.4.1 rejects a directive on a variable definition, so route returns Forward and the write is not served. With no upstream the proxy refuses and does not mark stale.
- F09-2 - still-open - The seam is still in the production store binary. No src path outside tests calls it, and no route or env sets it. Hygiene only; Q3 says do not block acceptance on compiling it out.

## Verdict: ACCEPT

Stage 3 closes the round-1 serve-or-refuse, document-shape, and living-process commit-reconciliation blockers, and the two items left unbuilt are unreachable while one process holds the embedded store.

**WARNING: ACCEPT with 3 unchecked prior blocker(s) (F10-1, F10-2, F11-1).**

### Blockers

- **F02-1** (prior, fixed) `eck/crates/crm-gateway/src/state.rs:299` - Fragment-wrapped view mutations and JSON batches can escape the native serve-or-refuse gate, mark local state stale, and reach a configured upstream.
- **F02-2** (prior, fixed) `eck/crates/crm-gateway/src/state/write.rs:188` - Native mutation execution can commit a write whose GraphQL document fails validation. Resolver inputs come from matching variable names even when the document omits their argument bindings.
- **F03-1** (prior, fixed) `eck/crates/crm-gateway/src/state.rs:319` - A view mutation wrapped in a named or inline fragment bypasses the native view-write route, marks the stored state stale, and is forwarded instead of being served or refused by the view rule.
- **F03-2** (prior, fixed) `eck/crates/crm-store/src/standalone.rs:1123` - A commit timeout or other ambiguous commit error is classified as `Fault`, causing a refusal with no memory swap and no frames even if the transaction actually committed; a crash or panic between commit and publication has the same lost-event window.
- **F04-1** (prior, fixed) `eck/crates/crm-gateway/src/state.rs:323` - A view mutation wrapped in a top-level fragment spread or inline fragment, or sent in a batched JSON array, is not detected as a view write: handle() marks the stored state stale and forwards it. With an upstream configured the reference executes the view mutation (breaking 'never forwarded - the reference is not to learn of it'); without one the client gets a named refusal but the stale mark persists, so every later native state read is wrongly refused until re-import. This breaks invariant 5 and write.rs's own rule that a refusal which changed nothing is no reason to mark the state stale.
- **F05-1** (prior, fixed) `eck/crates/crm-gateway/src/state.rs:319` - A mutation whose root selection is a fragment spread or an inline fragment containing a view mutation never enters view_write. handle collects only Selection::Field names, so the Option collect fails, collect_fields still resolves updateView, and the handler marks the workspace state stale and returns Forward. With no upstream, forward then refuses, after the stale mark is stored, and later native reads and view writes stay refused until a new import.
- **F10-1** (prior, not-checked) `eck/crates/crm-gateway/src/stream.rs:473` - A queued metadata frame can enter the SSE response after its session expires or its registration is cut during an in-flight liveness check.
- **F10-2** (prior, not-checked) `eck/crates/crm-gateway/src/state/write.rs:175` - The observed-document gate and response projector can commit a mutation whose GraphQL selection fails validation.
- **F11-1** (prior, not-checked) `eck/crates/crm-gateway/src/stream.rs:485` - A stream can still emit a frame after its session is closed or expires when that transition occurs while the per-frame asynchronous liveness check is pending: `cut` is checked only before the await, the expiry deadline is no longer selected, and neither is rechecked before the frame is returned.

### Unproven scenarios

- The stage-3 oracles and the supervisor's no-upstream gateway run were not re-executed in this review.
- The reconcile branch where the mark moves to a different change between a failed commit and the re-read is not tested; it cannot run while one process holds apply_lock across both.
- A process or spawned task that stops after commit and before swap/publish (invariant 6): the next read reloads, and the live frame is not replayed from crm_state_event.
- Two OS processes writing one store, and an import overlapping a view write, which need a shared-store mode.
- The raw reader/ recordings were not opened; rule 17 was read as written. derive-view-rules.mjs was not run, and the claim that all 13 stock mutations were served was not re-checked.

### First-run checklist (observable)

- [ ] A plain updateView logs "a view write committed" with revision one higher than the mark before the gesture, then "the frames of a view write published" with delivered at least 1. The second session's SSE body contains "event: next" and a metadataEvents recordId of that view. FindAllViews shows the written value. The mark is format 2, stale null, the same generation, revision increased by 1.
- [ ] A named-fragment updateView and a one-element JSON array whose query is updateView each log a named refusal (fragment, or a batch that holds a view mutation) and do not log "marked stale". The next state read logs "state read served natively". The mark's stale stays null and the revision is unchanged.
- [ ] An updateView that declares and supplies $input but does not bind it logs "refused: a view write is not served", and the mark revision is unchanged.
- [ ] The live twin prints no "PROOF MISSING" line, differences 0, leftover 0, and the report's proofProblems is []. State replay may show 5 FindMinimalMetadata differences and only collectionHashes hash paths; that is the known reference drift after the base import, not an engine mismatch. A client exit code 0 does not replace these lines.
- [ ] The gateway process is still alive at the end of the run: no tokio I/O-driver abort and no Windows error 1450.
