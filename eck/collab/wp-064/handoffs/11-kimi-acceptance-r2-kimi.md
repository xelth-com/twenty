# Handoff 11 - Kimi (kimi): acceptance-r2-kimi

Date: 2026-11-23 03:47 local. Author: Kimi (kimi) (model kimi-code/k3.1-pro, effort tier in the model id), kimi-cli (version unknown).
Reviewer: kimi :: kimi-code/k3.1-pro [kimi] (provider from roster, model from roster; engine kimi (C:\Users\Dmytro\.kimi-code\bin\kimi.exe); provider fingerprint 282da20c8e15; harness kimi-cli (version unknown)).
Preflight: ok: signed in (~/.kimi-code/credentials) - Kimi Code plan (managed oauth).
Effort: nothing sent (requested high, mapping model-tier, by caps-v1: engine kimi, the tier is part of the model id; not confirmed by the provider). Consultation id: 9b0606d5-510f-4385-8ff6-83740998048d.
Invocation: `codex-consult.ps1` (mode: new, sandbox: read-only, purpose: acceptance). Argv: `kimi -p Your brief is the file C:\Users\Dmytro\AppData\Local\Temp\codex-consult-prompt-fb84a987a7e34e278fbb983ef568fd31.txt. Read it completely first, then follow it; answer in the format it requires. --output-format stream-json -m kimi-code/k3.1-pro` (a pointer to the prompt file, inline in argv: --prompt).
Isolation: the reviewer ran in a throwaway git worktree `C:\Users\Dmytro\AppData\Local\Temp\c3-kimi-wt-badd95ed39104f6db4869a7ede566bbc` of HEAD 0f96001625bb (removed after the run). The main working tree was dirty at launch; the reviewer saw the committed HEAD only.
Parent thread: (none - new thread). Result thread: `session_334abe24-9e9d-49fe-bf95-4fedf696e0fc` (source: events).
Brief: `eck/collab/wp-064/handoffs/06-fable-acceptance-round2.md` (sha256 5501624a5dff). Reviewed: 0f96001625, base 0f96001625bbc5c9b61ff219b37ff70ba0f61097, tree sha256 bf90b2e2e1a9, 0 changed files.
Bridge outcome: usable reply. Wall time: 372.3 s. Tokens: not reported by kimi.
Engine turns: 1.
Timeout: 3600 s (the default of purpose acceptance); continuation after a timeout kill: up to 900 s. Range: `2982118be8^1..2982118be8` - the range changes 37 files, 4166 lines (4004 insertions, 162 deletions).
Verdict: HOLD - Stage 3 resolves most round-1 findings, but F09-1 still permits invalid variable-definition directives and a residual stream race can emit a frame after session closure or expiry. Findings: 1 blocker, 0 major, 0 minor, 0 note (F11-1, tracked in `findings.json`). Structured reply (prompt-only transport): `handoffs/11-kimi-acceptance-r2-kimi.reply.json`.
Raw event stream: `handoffs/11-kimi-acceptance-r2-kimi.events.jsonl`.
Verbatim reply follows.

---

**Verdict: HOLD.** Most round-1 issues are fixed, but one known document-gate blocker and one residual stream-liveness blocker remain.

## Q1 — My round-1 findings

- **F03-1: resolved.** Root fields are resolved through fragments before routing (`crm-gateway/src/state.rs:375-392`); batches containing view mutations are refused (`state.rs:340-351`), and no-upstream forwarding refuses before marking stale (`state.rs:293-305`). Routing tests assert no forward, stale mark, or write.
- **F03-2: partly resolved.** Every commit error now rereads the mark and reconciles by change ID (`crm-store/src/standalone.rs:1238-1245`, `standalone.rs:368-390`), including a typed conflict after commit. The explicitly recorded process-death/panic window between commit and publication remains (`crm-gateway/src/state/write.rs:283-309`).
- **F03-3: not fixed, accepted as a shared-store follow-up.** Import/write overlap remains unbuilt. It is unreachable in the supported embedded-store mode because another process cannot open the store.
- **F03-4: resolved.** Reference rule 17 now records identical WORKSPACE-view events and view visibility for the object-restricted subscriber (`docs/upstream/14-view-writes-observed.md:813`).
- **F03-5: resolved for the supported architecture.** Real concurrent tasks race on one store (`crm-store/tests/state.rs:729-779`), gateway writes run concurrently (`view_writes.rs:931-1010`), and commit outcomes are injected. Cross-process behavior remains a follow-up.
- **F03-6: resolved.** `Normaliser::ingest_rest` rejects missing/non-string and duplicate IDs before import (`crm-state/src/norm.rs:181-217`).

Other prior statuses are reported individually in `prior_findings`.

## Q2 — Stage-3 defects

**F09-1 remains open (blocker).** `observed_document` compares variable names/types and rejects defaults (`crm-gateway/src/state/write.rs:516-530`), but never inspects variable-definition directives; its directive check covers only the operation and root field (`write.rs:497-500`). Thus `$id: String! @skip(if: true)` retains the recorded name/type shape and can be served although the reference rejects it. The regression cases omit this location (`view_writes.rs:591-644`). Require named refusal with zero writes and frames.

**Finding #1, superseding F02-7 (blocker):** the frame branch checks `cut` and then awaits `alive`, but returns the frame without rechecking either `cut` or the expiry deadline (`crm-gateway/src/stream.rs:473-488`). Sign-out can set `cut` while that await is pending. Expiry is also possible during the store read because `session_is_live` captures `now` before awaiting (`identity.rs:448-457`). Existing tests close or expire before polling, so they miss this interleaving. Recheck closure and deadline after liveness returns, and evaluate expiry with fresh time.

I found no new lock-ownership or reconciliation defect: early returns drop the owned guard, the spawned task owns it through swap/publication, and all commit errors reconcile. I read the named current code and tests, not every one of the 37 changed files or all recordings, and ran no commands as required.

## Q3 — `CommitFault`

Acceptable as it stands. It defaults to `None`, is one-shot and `#[doc(hidden)]`; production-source searches found only its store implementation/re-export, with calls confined to integration tests. No HTTP, environment, or configuration path reaches it. Compilation behind a feature would be hygiene, not a release requirement.

## Q4 — Recorded but not built

These do not independently justify holding the current embedded, single-process package: shared-store import/write coordination and cross-process delivery belong to that future mode, and the commit-to-publication crash window has correct reads but a documented lost live announcement. They must remain explicit follow-ups, not claimed as proven behavior.

## Requested checks

- **RC1 (F09-1):** In `eck`, workspace-write: add the variable-definition-directive case to `only_the_observed_document_is_served`, then run `cargo test -p crm-gateway --test view_writes only_the_observed_document_is_served -- --nocapture`. Require `eck_unsupported`, zero writes and frames. Budget: 10 minutes.
- **RC2 (finding #1):** In `eck`, workspace-write: add stream tests with a manually paused `alive` future; start the frame check, close the session or pass expiry, then release `alive=true`; run `cargo test -p crm-gateway stream::tests -- --nocapture`. Require no frame and stream termination. Budget: 15 minutes.
- **RC3:** In `eck`, workspace-write: run `cargo test -p crm-store --test state && cargo test -p crm-gateway --test routing && cargo test -p crm-gateway --test view_writes`. All existing and new regressions must pass. Budget: 20 minutes.

---

### Findings

- **F11-1** [blocker] `eck/crates/crm-gateway/src/stream.rs:485`, `eck/crates/crm-gateway/src/stream.rs:494`, `eck/crates/crm-gateway/src/identity.rs:449`, `eck/crates/crm-gateway/src/identity/ops.rs:521` - A stream can still emit a frame after its session is closed or expires when that transition occurs while the per-frame asynchronous liveness check is pending: `cut` is checked only before the await, the expiry deadline is no longer selected, and neither is rechecked before the frame is returned. Trigger: A frame is ready and the stream enters `alive`; sign-out revokes the session and calls `close_session`, or the expiry instant passes, before the pending liveness future returns true from an already-started check. Evidence: read-code: The receive branch evaluates `cut` before awaiting `alive` and then returns `f` without another cut/deadline check; the timer branch has the same post-await gap.; read-code: `session_is_live` captures `now` before awaiting the identity-store read, so expiry during that await is evaluated using stale time.; read-code: Sign-out revokes and then closes streams, while tests cover closure/expiry before polling rather than during a pending liveness check. Verify: Add a stream unit test whose `alive` future is manually paused; poll a ready frame until liveness is pending, call `close_session` (and separately pass the expiry deadline), release `alive=true`, and assert that no frame is emitted and the body ends. Remedy: After every liveness await, recheck `cut` and the expiry deadline before producing any frame; compute expiry from fresh time after the identity-store read or otherwise make the liveness result current at emission. Supersedes: F02-7.

### Prior findings

- F02-1 - fixed - Fragment and batch routing plus no-upstream refusal now prevent the stale mark and upstream escape.
- F02-2 - fixed - Missing bindings, incompatible declarations and the other original shapes are gated; the separately listed variable-directive residual remains F09-1.
- F02-3 - fixed - Every commit error, including a reported conflict, is reconciled against the transactional change ID.
- F02-4 - fixed - Caller computation occurs after acquiring the owned write lock on every attempt.
- F02-5 - still-open - Shared-store import/write overlap is deferred and unreachable in the current embedded single-process mode.
- F02-6 - fixed - Reference rule 17 establishes identical delivery and view reads for the restricted subscriber.
- F02-7 - still-open - The original queued-frame case is fixed, but finding #1 identifies the remaining close/expiry-during-liveness race.
- F02-8 - fixed - Registration serials prevent an old guard from removing a replacement.
- F02-9 - fixed - The write guard rejects a differing workspace and import rejects mixed workspace IDs.
- F02-10 - fixed - Missing/failed final proof and unexpected differences populate proofProblems and force nonzero exit.
- F02-11 - fixed - Duplicate hash collection names are rejected during import and reload.
- F02-12 - fixed - Format-2 reads require control and exact view/entity/root counts.
- F03-1 - fixed - Named and inline root fragments enter the native refusal path without forwarding or stale marking.
- F03-2 - still-open - Commit-error reconciliation is fixed; process death between commit and publication remains an explicit follow-up.
- F03-3 - still-open - Shared-store replacement during the commit-to-publish window remains deferred and currently unreachable.
- F03-4 - fixed - The restricted-object behavior is now observed and matches the implementation.
- F03-5 - fixed - Concurrent store/gateway tests and commit-fault injection now cover the supported single-process architecture.
- F03-6 - fixed - REST ingestion rejects missing/non-string and duplicate IDs before state replacement.
- F04-1 - fixed - Fragments and view-containing batches no longer forward or mark stale; no-upstream requests refuse before writes.
- F04-2 - still-open - Lost commit acknowledgements reconcile correctly; the separate process-death publication gap remains documented.
- F04-3 - fixed - Eight actual concurrent tasks per round prove one winner, contiguous revisions and undoubled events.
- F04-4 - fixed - The recorded-rule effects test finds no same-ID remove/put case, including singular-via-plural execution.
- F04-5 - fixed - The createView Moved-retry and concurrent-create tests verify returned/stored IDs and single publication.
- F05-1 - fixed - Fragment-wrapped view mutations are natively refused without stale marking or forwarding.
- F05-2 - fixed - Ambiguous non-conflict commit outcomes are decided by rereading the mark and change ID.
- F05-3 - fixed - Batches containing view mutations refuse whole; no-upstream batches refuse before any stale write.
- F09-1 - still-open - Variable-definition directives remain unchecked at state/write.rs:516-524; operation/root directives alone are rejected.
- F09-2 - fixed - Confirmed acceptable: the hook defaults to None, is one-shot/doc-hidden, and only integration tests call it.

## Verdict: HOLD

Stage 3 resolves most round-1 findings, but F09-1 still permits invalid variable-definition directives and a residual stream race can emit a frame after session closure or expiry.

### Blockers

- **F11-1** `eck/crates/crm-gateway/src/stream.rs:485`, `eck/crates/crm-gateway/src/stream.rs:494`, `eck/crates/crm-gateway/src/identity.rs:449`, `eck/crates/crm-gateway/src/identity/ops.rs:521` - A stream can still emit a frame after its session is closed or expires when that transition occurs while the per-frame asynchronous liveness check is pending: `cut` is checked only before the await, the expiry deadline is no longer selected, and neither is rechecked before the frame is returned. Verify: Add a stream unit test whose `alive` future is manually paused; poll a ready frame until liveness is pending, call `close_session` (and separately pass the expiry deadline), release `alive=true`, and assert that no frame is emitted and the body ends. Remedy: After every liveness await, recheck `cut` and the expiry deadline before producing any frame; compute expiry from fresh time after the identity-store read or otherwise make the liveness result current at emission.
- **F02-1** (prior, fixed) `eck/crates/crm-gateway/src/state.rs:299` - Fragment-wrapped view mutations and JSON batches can escape the native serve-or-refuse gate, mark local state stale, and reach a configured upstream.
- **F02-2** (prior, fixed) `eck/crates/crm-gateway/src/state/write.rs:188` - Native mutation execution can commit a write whose GraphQL document fails validation. Resolver inputs come from matching variable names even when the document omits their argument bindings.
- **F03-1** (prior, fixed) `eck/crates/crm-gateway/src/state.rs:319` - A view mutation wrapped in a named or inline fragment bypasses the native view-write route, marks the stored state stale, and is forwarded instead of being served or refused by the view rule.
- **F03-2** (prior, still-open) `eck/crates/crm-store/src/standalone.rs:1123` - A commit timeout or other ambiguous commit error is classified as `Fault`, causing a refusal with no memory swap and no frames even if the transaction actually committed; a crash or panic between commit and publication has the same lost-event window.
- **F04-1** (prior, fixed) `eck/crates/crm-gateway/src/state.rs:323` - A view mutation wrapped in a top-level fragment spread or inline fragment, or sent in a batched JSON array, is not detected as a view write: handle() marks the stored state stale and forwards it. With an upstream configured the reference executes the view mutation (breaking 'never forwarded - the reference is not to learn of it'); without one the client gets a named refusal but the stale mark persists, so every later native state read is wrongly refused until re-import. This breaks invariant 5 and write.rs's own rule that a refusal which changed nothing is no reason to mark the state stale.
- **F05-1** (prior, fixed) `eck/crates/crm-gateway/src/state.rs:319` - A mutation whose root selection is a fragment spread or an inline fragment containing a view mutation never enters view_write. handle collects only Selection::Field names, so the Option collect fails, collect_fields still resolves updateView, and the handler marks the workspace state stale and returns Forward. With no upstream, forward then refuses, after the stale mark is stored, and later native reads and view writes stay refused until a new import.

### Unproven scenarios

- Process death or panic after durable commit but before swap/publication can still lose the live announcement.
- Shared-store cross-process writers, import/write overlap, and cross-process stream delivery are not implemented or proven.
- The reconcile branch where the mark moves to another change during failed-commit reread is untested; the current process-level apply lock makes it unreachable in supported operation.
- Real client disconnect timing and first-run behavior were not executed in this read-only consultation; the remaining diff files and recordings outside the named paths were not read.

### First-run checklist (observable)

- [ ] Startup reports a readable format-2 state with the expected generation/revision and row counts, no stale mark, and no damaged-control/count error before native writes are accepted.
- [ ] With no upstream, fragment-wrapped and batched view mutations, forwarded-class mutations, and invalid document shapes produce named refusals with zero forwarded requests, stale marks, store writes, and frames.
- [ ] Every successful mutation logs `a view write committed` followed by `the frames of a view write published`; revision/event counts and the subsequent state read match that one change.
- [ ] Any `the stored state moved` retry recomputes the caller and produces exactly one final commit/event batch; exhausted retries produce no commit for that request.
- [ ] A commit error logs whether reconciliation found the change landed or nothing landed; an unknown outcome explicitly drops loaded state and closes workspace streams, with no success response unless the change ID was found.
- [ ] Sign-out, revocation, expiry, and identity-store read failure terminate the affected stream with no subsequent metadata frame, including when closure occurs during a liveness check.
- [ ] Exit 0 from the live twin is accompanied by `proofProblems: []`, zero leftovers, no unexpected final-read differences, and final revision/event counts matching the successful mutations.
