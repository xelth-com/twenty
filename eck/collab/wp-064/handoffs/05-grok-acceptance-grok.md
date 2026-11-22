# Handoff 05 - Grok (grok): acceptance-grok

Date: 2026-11-22 23:10 local. Author: Grok (grok) (model grok-4.7, effort high), grok-cli 1.0.77.
Reviewer: grok :: grok-4.7 [grok] (provider from roster, model from roster; engine grok (C:\Users\Dmytro\.grok\bin\grok.exe); provider fingerprint 8c4f8ce6de16; harness grok-cli 1.0.77).
Preflight: ok: signed in (usable reply 31 min ago).
Effort: high sent (requested high, mapping grok-v1, by caps-v1: engine:grok, any model; not confirmed by the provider). Consultation id: c15fc3cb-c276-4781-bb25-1caae79b5b18.
Invocation: `codex-consult.ps1` (mode: new, sandbox: read-only, purpose: acceptance). Argv: `grok --prompt-file C:\Users\Dmytro\AppData\Local\Temp\codex-consult-prompt-6858aa6ca48a48469fc914fc57c74f16.txt --output-format streaming-json -m grok-4.7 --reasoning-effort high --disable-web-search --tools read_file,list_dir,grep --disallowed-tools use_tool,search_tool,write,run_terminal_command --permission-mode dontAsk --no-subagents` (prompt from a file: --prompt-file).
Parent thread: (none - new thread). Result thread: `01a20542-c240-7b22-9af9-6162d945c16a` (source: events).
Brief: `eck/collab/wp-064/handoffs/01-fable-acceptance.md` (sha256 ad10feabddd4). Reviewed: 38d8228d4c, base 38d8228d4c5cbf84ab2b6402539d8a1447282354, tree sha256 ca1f9ccc7d43, 0 changed files.
Bridge outcome: usable reply. Wall time: 860.5 s. Tokens: in 142901 (cached 1938304), out 47260, reasoning 40540.
Engine turns: 1 (each one a SuperGrok subscription prompt).
Timeout: 3600 s (the default of purpose acceptance); continuation after a timeout kill: up to 900 s. Range: `ea243827bd^1..ea243827bd` - the range changes 157 files, 30337 lines (30072 insertions, 265 deletions).
Verdict: HOLD - A view mutation whose root selection is a fragment spread or an inline fragment is marked stale and forwarded, so the serve-or-refuse gate is not kept on every input path. Findings: 1 blocker, 1 major, 1 minor, 0 note (F05-1..F05-3, tracked in `findings.json`). Structured reply (prompt-only transport): `handoffs/05-grok-acceptance-grok.reply.json`.
Raw event stream: `handoffs/05-grok-acceptance-grok.events.jsonl`.
Verbatim reply follows.

---

# WP-064 acceptance

**HOLD.** A direct root field is one transaction, retried when the mark moves, published after commit, and the work-plan numbers match the notes. A view mutation whose root selection is a fragment is marked stale and forwarded (finding #1).

## Q1

`writing` is held from the state read through `publish` (`crm-gateway/src/state/write.rs` 208, 305-306) inside `tokio::spawn` (148-152). A dropped client still commits, swaps and publishes, and a second write in this process cannot publish earlier. A `Moved` retry mints new ids (76-88). The HTTP body is the attempt whose `commit` returned `Ok` (297-307). The generation and revision compare runs before the row writes (`crm-store/src/standalone.rs` 412-416). Same-process `replace_state` holds `apply_lock` for its whole transaction (1027, 1115).

Two processes do not share that lock. Both write the mark, so a mismatch or a `TransactionConflict` at commit is `Moved` (1123-1125, 1491-1496) and the rule runs again, at most four times. The other process's streams get no frame (decision 8, out of scope). `current_marked` reloads when generation or revision differs (`state.rs` 189-205). A crash after `commit` `Ok` and before `publish` keeps the new revision and drops the frame. A panic in the task is a named refusal of a write that landed (`write.rs` 155-158). That is finding #2.

## Q2

Causes come from `take_errors`. `NotExecuted` is dropped. The transaction is cancelled (1127-1131, 1484-1507). A timeout is `Fault` and is not retried (`write.rs` 313-315). `TransactionConflict` is `Moved` even beside another statement error (1951-1955). The 4.0.1 note says a conflict at `COMMIT` means that attempt did not commit, so the retry is a fresh apply. The write path sets no client timeout around `commit`. Any other `commit` `Err` is `Fault`: named refusal, no swap, no frame, and no re-read of the mark. A lost acknowledgement after the server committed is then a false refusal, a missed frame, and a second apply if the client retries. A failed statement list returns before `commit`.

## Q3

One direct root field is required (`write.rs` 117-130). On that path, aliases and `@skip` / `@include` are refused in `collect_fields` (`crm-state/src/query.rs` 185-196). Two roots are refused (`view_writes.rs` 444-468). Unknown ids, UNLISTED views, unreadable objects and unobserved INDEX writes are refusals (`crm-views/src/apply.rs` 166-206). `view.workspace_id` is not compared with the caller. This store is one workspace, so a foreign id is absent.

A root fragment spread or inline fragment never enters `view_write`. `handle` keeps only `Selection::Field` (`state.rs` 319-327). `collect_fields` still resolves `updateView`, then `stale` and `Forward` run (333-358). With no upstream the refusal happens after the mark is stale (`proxy.rs` 328-330, 406-408). Later view reads and writes stay refused until a new import. Finding #1. A JSON array takes `note_unreadable` (`state.rs` 271-282, 299-300): the same stale mark, then the same refusal, and no invented view body. Finding #3. Omitted variables receive their defaults (`query.rs` 109-136). The recorded requests send the variables.

## Q4

Frames go to every open stream of the session workspace (`stream.rs` 195-224, `startup.rs` 462-466). Another workspace is skipped. An API key is refused before `open_in` (251-255). Registered queries are not read. Document 14 §4.4 says metadata events arrive with none registered, and rule 14 sends a WORKSPACE view to every session. Frames are not filtered by object readability. `try_send` does not wait. A full channel closes that stream alone. `writing` covers commit and publish, so one process publishes in commit order. A later frame that does not fit leaves the earlier frames queued and then ends the stream.

## Q5

The missing test is two overlapping `write_state_change` calls on one store. The row's transaction, hashes, event, `FindAllViews`, `FindMinimalMetadata` and named refusals are shown for one writer: sequential store tests, six gateway tests, live twin 71/71, gateway twin 358 equal, 126 by name, 80 not compared, 0 different. Those 80 name rows an earlier named refusal never stored. The live twin sent the frontend's concurrent pairs one after another. No oracle overlaps an import with a commit. The browser filter chips and the first INDEX override are decided follow-ups. Record replay's two differences are the existing workflow drift.

## Q6

Format 2 is a sound base when `ord` stays the creation counter (`viewstate.rs` 491-499), hash tokens stay opaque control values a write replaces (`write.rs` 488), and view field groups stay entities plus `field_group_order`. The importer keeps a view's `overrides` and `universalOverrides` (`viewimport.rs` 179-182). A store imported before that fix lacks the All Rockets entry and must be imported again. The reference's child order after a create or a destroy is not this `ord` and needs a new format. An INDEX view with no override entry still refuses `updateView` by name.

Not read: `apply.rs` below the guards, the corpus diff tools, the recording JSON, and `compat/view-rules.json`.

## Requested checks

RC1. cwd: repository root. Permission: workspace-write. Start the gateway on a fresh format-2 copy with native state, identity and writes on and `ECK_CRM_UPSTREAM` unset. POST `/metadata` a mutation whose only root selection is a fragment spread of `updateView` for a real view id. Settles finding #1: the body is a named refusal and `crm_state_mark:current` still has `stale` null and the same revision. Budget: one request.

RC2. cwd: `eck`. Permission: workspace-write. Run two overlapping `StandaloneStore::write_state_change` calls that share generation and revision and rename one view to two names. Settles the unproven race: one `Ok`, one `StateWriteError::Moved`, stored text equal to the winner, revision increased by 1. Budget: one in-memory test, under a minute.


---

### Findings

- **F05-1** [blocker] `eck/crates/crm-gateway/src/state.rs:319`, `eck/crates/crm-gateway/src/state.rs:351`, `eck/crates/crm-gateway/src/proxy.rs:406` - A mutation whose root selection is a fragment spread or an inline fragment containing a view mutation never enters view_write. handle collects only Selection::Field names, so the Option collect fails, collect_fields still resolves updateView, and the handler marks the workspace state stale and returns Forward. With no upstream, forward then refuses, after the stale mark is stored, and later native reads and view writes stay refused until a new import. Trigger: POST /metadata of a document such as mutation { ...F } fragment F on Mutation { updateView(id: $id, input: $input) { id } }, with native state on and ECK_CRM_UPSTREAM unset. Evidence: read-code: The root scan maps Field to Some(name) and every other selection to None. Option::collect then yields None, so view_write is skipped. The following collect_fields success path calls stale and returns Forward.; read-code: StateVerdict::Forward calls forward, which returns the no-upstream named refusal only after handle has already returned. stale was written inside handle.; read-code: A later view write sees current.stale and is refused by name. Verify: POST the fragment document at a real view id on a gateway with no upstream, then read crm_state_mark:current. The defect is confirmed if stale is set or the revision changed while the response is a refusal. Remedy: Resolve root fields with collect_fields before the branch. If any root is a view mutation, call view_write and do not call stale. If collect_fields fails, refuse by name with no store write.
- **F05-2** [major] `eck/crates/crm-store/src/standalone.rs:1123`, `eck/crates/crm-gateway/src/state/write.rs:313` - A commit error that is not a TransactionConflict is Fault. The gateway then refuses by name, skips swap and publish, and does not re-read the mark. If that error is a lost acknowledgement after the server committed, the client is told the write failed, connected subscribers miss the frame, and a client retry applies the mutation a second time. The in-memory copy catches up only on a later current_marked. Trigger: tx.commit().await returns a transport or other non-conflict Err after the datastore has committed the state change. Evidence: read-code: commit Err is passed to classify_state_errors. Only TransactionConflict or the text 'This transaction can be retried' becomes Moved. Timeout and every other cause become Fault. There is no client timeout around this commit.; read-code: Ok swaps and publishes. Fault returns by_name immediately and leaves the loaded state unchanged.; read-code: A TransactionConflict at COMMIT is documented as the attempt that did not commit. Other commit errors are not given that guarantee. Verify: Inject a commit failure after the datastore has applied the mark revision and assert whether the HTTP body is a refusal, whether a frame was published, and whether a second identical request creates a second row. Remedy: On commit Err, re-read the mark and the touched rows in one read. If generation matches and revision equals the change's new revision and the row text matches, swap, publish and return the answer already projected. If the revision did not move, refuse and do not retry a create.
- **F05-3** [minor] `eck/crates/crm-gateway/src/state.rs:273`, `eck/crates/crm-gateway/src/state.rs:299`, `eck/crates/crm-gateway/src/proxy.rs:406` - A /metadata body that is not one JSON object, including a batched JSON array, is marked stale before forward discovers that no upstream is configured. The batch is not given a guessed view answer, and the stale mark still makes later native state reads and view writes refuse until re-import, even though nothing was applied. Trigger: POST /metadata with Content-Type JSON and a body that is a JSON array, native state on, ECK_CRM_UPSTREAM unset. Evidence: read-code: A non-object body calls note_unreadable, which calls stale and, on success, returns Forward.; read-code: forward returns the no-upstream refusal when extras.no_upstream is set, after handle has already returned Forward. Verify: POST a one-element JSON array whose query is updateView, with no upstream, then read the mark. Confirmed if stale is non-null and the view row is unchanged. Remedy: When no upstream is configured, refuse an unreadable /metadata body by name and do not write the stale mark. Keep the stale mark for a body that was actually forwarded.

### Prior findings

_(none)_

## Verdict: HOLD

A view mutation whose root selection is a fragment spread or an inline fragment is marked stale and forwarded, so the serve-or-refuse gate is not kept on every input path.

### Blockers

- **F05-1** `eck/crates/crm-gateway/src/state.rs:319`, `eck/crates/crm-gateway/src/state.rs:351`, `eck/crates/crm-gateway/src/proxy.rs:406` - A mutation whose root selection is a fragment spread or an inline fragment containing a view mutation never enters view_write. handle collects only Selection::Field names, so the Option collect fails, collect_fields still resolves updateView, and the handler marks the workspace state stale and returns Forward. With no upstream, forward then refuses, after the stale mark is stored, and later native reads and view writes stay refused until a new import. Verify: POST the fragment document at a real view id on a gateway with no upstream, then read crm_state_mark:current. The defect is confirmed if stale is set or the revision changed while the response is a refusal. Remedy: Resolve root fields with collect_fields before the branch. If any root is a view mutation, call view_write and do not call stale. If collect_fields fails, refuse by name with no store write.
- **F02-1** (prior, not-checked) `eck/crates/crm-gateway/src/state.rs:299` - Fragment-wrapped view mutations and JSON batches can escape the native serve-or-refuse gate, mark local state stale, and reach a configured upstream.
- **F02-2** (prior, not-checked) `eck/crates/crm-gateway/src/state/write.rs:188` - Native mutation execution can commit a write whose GraphQL document fails validation. Resolver inputs come from matching variable names even when the document omits their argument bindings.
- **F03-1** (prior, not-checked) `eck/crates/crm-gateway/src/state.rs:319` - A view mutation wrapped in a named or inline fragment bypasses the native view-write route, marks the stored state stale, and is forwarded instead of being served or refused by the view rule.
- **F03-2** (prior, not-checked) `eck/crates/crm-store/src/standalone.rs:1123` - A commit timeout or other ambiguous commit error is classified as `Fault`, causing a refusal with no memory swap and no frames even if the transaction actually committed; a crash or panic between commit and publication has the same lost-event window.
- **F04-1** (prior, not-checked) `eck/crates/crm-gateway/src/state.rs:323` - A view mutation wrapped in a top-level fragment spread or inline fragment, or sent in a batched JSON array, is not detected as a view write: handle() marks the stored state stale and forwards it. With an upstream configured the reference executes the view mutation (breaking 'never forwarded - the reference is not to learn of it'); without one the client gets a named refusal but the stale mark persists, so every later native state read is wrongly refused until re-import. This breaks invariant 5 and write.rs's own rule that a refusal which changed nothing is no reason to mark the state stale.

### Unproven scenarios

- Two overlapping write_state_change calls on one store (the stale-revision tests run one after another).
- An import in another process committing after this process's commit returns and before publish.
- A commit Err that arrives after the server has committed.
- Variable defaults on a view mutation compared with the reference.
- A signed-in subscriber who cannot read the view's object, and whether that session receives the WORKSPACE frame.

### First-run checklist (observable)

- [ ] The gateway log shows `a view write committed` with revision one higher than the mark before the gesture, then `the frames of a view write published` with delivered at least 1 and closed 0, while a second session's stream is open.
- [ ] That second session's SSE body contains `event: next` and a metadataEvents entry whose recordId is the written row, and whose updatedCollectionHash equals the matching token in FindMinimalMetadata read after the HTTP response.
- [ ] FindAllViews after the response shows the written value. The stored mark is format 2, stale null, the same generation, and revision increased by 1.
- [ ] A mixed document or deleteView logs `refused: a view write is not served`, and the mark revision is unchanged and stale is still null.
- [ ] The gateway process is still alive at the end of the run: no tokio I/O-driver abort and no Windows error 1450. A client exit code 0 does not replace these four observations.
