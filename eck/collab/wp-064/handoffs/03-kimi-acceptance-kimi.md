# Handoff 03 - Kimi (kimi): acceptance-kimi

Date: 2026-11-22 23:01 local. Author: Kimi (kimi) (model kimi-code/k3.1-pro, effort tier in the model id), kimi-cli (version unknown).
Reviewer: kimi :: kimi-code/k3.1-pro [kimi] (provider from roster, model from roster; engine kimi (C:\Users\Dmytro\.kimi-code\bin\kimi.exe); provider fingerprint 282da20c8e15; harness kimi-cli (version unknown)).
Preflight: ok: signed in (usable reply 35 min ago).
Effort: nothing sent (requested high, mapping model-tier, by caps-v1: engine kimi, the tier is part of the model id; not confirmed by the provider). Consultation id: 9cb47e7b-3550-4e34-8df1-bb535634e042.
Invocation: `codex-consult.ps1` (mode: new, sandbox: read-only, purpose: acceptance). Argv: `kimi -p Your brief is the file C:\Users\Dmytro\AppData\Local\Temp\codex-consult-prompt-0275634d880e4147911c7f4102ba2277.txt. Read it completely first, then follow it; answer in the format it requires. --output-format stream-json -m kimi-code/k3.1-pro` (a pointer to the prompt file, inline in argv: --prompt).
Isolation: the reviewer ran in a throwaway git worktree `C:\Users\Dmytro\AppData\Local\Temp\c3-kimi-wt-406d7d4748984d908181db1eed583c02` of HEAD 38d8228d4c5c (removed after the run). The main working tree was dirty at launch; the reviewer saw the committed HEAD only.
Parent thread: (none - new thread). Result thread: `session_a5d75ce0-3c1e-4d78-b4a8-54830a95ee31` (source: events).
Brief: `eck/collab/wp-064/handoffs/01-fable-acceptance.md` (sha256 ad10feabddd4). Reviewed: 38d8228d4c, base 38d8228d4c5cbf84ab2b6402539d8a1447282354, tree sha256 ca1f9ccc7d43, 0 changed files.
Bridge outcome: usable reply. Wall time: 246.3 s. Tokens: not reported by kimi.
Engine turns: 1.
Timeout: 3600 s (the default of purpose acceptance); continuation after a timeout kill: up to 900 s. Range: `ea243827bd^1..ea243827bd` - the range changes 157 files, 30337 lines (30072 insertions, 265 deletions).
Verdict: HOLD - Fragment-wrapped view mutations can bypass the native serve-or-refuse path, and an ambiguous commit failure can be reported as a refusal after the write committed, without its frames. Findings: 2 blocker, 3 major, 1 minor, 0 note (F03-1..F03-6, tracked in `findings.json`). Structured reply (prompt-only transport): `handoffs/03-kimi-acceptance-kimi.reply.json`.
Raw event stream: `handoffs/03-kimi-acceptance-kimi.events.jsonl`.
Verbatim reply follows.

---

**Verdict: HOLD.** Findings are ordered most severe first.

## Q1 — Concurrency and failure interleavings

The generation-and-revision compare inside the transaction prevents an ordinary stale writer from overwriting a newer state (`crm-store/src/standalone.rs:404-417`). A `Moved` retry reconstructs the rule input and uses a fresh `Made`, so IDs, times, and tokens are regenerated (`crm-gateway/src/state/write.rs:207-246`). Disconnecting the HTTP client does not cancel the spawned write. Reloads compare both generation and revision.

Two defects remain. A commit error with an unknown outcome becomes `Fault`; the gateway then refuses without swapping or publishing, although the transaction may have committed (**finding #2**). A crash or task panic between commit and swap/publish has the same lost-announcement window (`write.rs:297-306`).

An import can also commit after the view write but before its publish. `swap` protects memory only if a reload has already observed that import; the old write’s frames are still published afterward (**finding #3**). Cross-process event delivery is explicitly unbuilt, so two gateways do not provide a global event order.

## Q2 — Failure classification

Pre-commit statement errors are cancelled in one transaction; I found no code path that intentionally applies a partial transaction. The defect is the unknown commit outcome: timeout and other commit errors are treated as proof that nothing changed (`standalone.rs:1123-1125`, `1484-1506`; `crm-store/src/state.rs:121`). They require reconciliation against the mark and persisted change/events, not an unconditional refusal or retry.

## Q3 — Input paths

**Finding #1:** a view mutation inside a named or inline fragment bypasses `view_write`. The first pass accepts only direct `Selection::Field` roots; the fallback resolves the fragment, marks state stale, and forwards the mutation. This violates the explicit never-forward/native-refusal rule.

Direct aliases, directives, repeated roots, mixed roots, and literal arguments reach named refusals. Variable defaults are applied. Batches are conservatively marked stale and forwarded rather than executed natively. Unknown/foreign view IDs fail through stored-state lookups, and object readability fails closed.

## Q4 — Streams

Workspace isolation is enforced by the session workspace, and one process holds its write lock through publication, preserving local commit/publish order. Publication is nonblocking; a full bounded channel closes only that subscriber.

There is no per-object authorization: every same-workspace stream receives every WORKSPACE-view frame (**finding #4**). Whether a subscriber lacking read access to the view’s object may receive its metadata and filter values was not observed in the reference. Cross-process ordering/delivery is not provided.

## Q5 — What the oracles do not prove

**The first missing test is two real writers racing on one SurrealDB store** (**finding #5**). Existing tests inject sequential stale revisions or a hook before one write; the live twin serializes the frontend’s concurrent pairs. Also unproved are commit-after-send timeout/panic, crash recovery, fragment routing, restricted-object stream delivery, and actual client disconnects. The offline twin leaves 80 cases not compared, and the browser covers 12 gestures.

## Q6 — Format 2, importer, and tokens

Stable creation `ord`, generation-plus-revision CAS, fresh random UUID hash tokens, and preservation of view overrides are suitable foundations in the paths read. **Finding #6:** malformed or duplicate REST IDs can be silently collapsed/dropped during import instead of stopping it.

Review was targeted to the named implementation and tests; I did not read all 157 changed files or recordings, and executed no commands.

## Requested checks

- **RC1 (finding #1):** In `eck`, workspace-write, after adding the regression test run `cargo test -p crm-gateway --test view_writes fragment_wrapped_view_mutations -- --nocapture`; named and inline fragments must produce `eck_unsupported`, with zero store/stale calls and no forwarding. Budget: 10 minutes.
- **RC2 (finding #2):** In `eck`, workspace-write, inject “commit durably, then return timeout” and run the new gateway/store regression test; observation must be reconciliation to one committed revision, one event batch, one publication—not refusal with a silent commit. Budget: 15 minutes.
- **RC3 (findings #3, #5):** In `eck`, workspace-write, run two `StateServing`/store instances racing 100 creates plus an import between commit and publish; assert serial revisions, no lost rows, no stale post-import frames, and bounded retries. Budget: 20 minutes.
- **RC4 (finding #4):** On a scratch workspace, run a reference/native twin with a subscriber denied `rocket` while another caller edits a WORKSPACE rocket view; compare that subscriber’s frames and state visibility. Budget: 15 minutes.
- **RC5 (finding #6):** In `eck`, workspace-write, run importer tests with missing, non-string, and duplicate REST IDs; every case must stop before any store write and name the malformed row. Budget: 10 minutes.

---

### Findings

- **F03-1** [blocker] `eck/crates/crm-gateway/src/state.rs:319`, `eck/crates/crm-gateway/src/state.rs:351` - A view mutation wrapped in a named or inline fragment bypasses the native view-write route, marks the stored state stale, and is forwarded instead of being served or refused by the view rule. Trigger: Send a mutation whose only root is `...F`, where fragment `F` contains `updateView` or another recognized view mutation. Evidence: read-code: The early `top` list returns `None` for every fragment spread or inline fragment, so the `view_write` branch is skipped.; read-code: The fallback resolves fields through fragments and routes a view mutation to `stale(...)` followed by `StateVerdict::Forward`. Verify: Add named-fragment and inline-fragment `updateView` cases through `StateServing::handle` and assert native handling or named refusal, with no forward and no stale mark. Remedy: Resolve root fields through fragments before choosing the view-write route, and send every document containing a recognized view mutation through the native shape gate.
- **F03-2** [blocker] `eck/crates/crm-store/src/standalone.rs:1123`, `eck/crates/crm-store/src/standalone.rs:1484`, `eck/crates/crm-gateway/src/state/write.rs:313` - A commit timeout or other ambiguous commit error is classified as `Fault`, causing a refusal with no memory swap and no frames even if the transaction actually committed; a crash or panic between commit and publication has the same lost-event window. Trigger: The database commits the transaction but the commit await returns a timeout/transport error, or the task stops after commit and before `swap`/`publish`. Evidence: read-code: Every non-conflict commit error is returned through `classify_state_errors`; there is no post-error read to establish whether the commit landed.; read-code: Timeouts and all other non-conflict causes become `Fault`.; read-code: Swap and publish occur only on `Ok`; `Fault` is refused immediately with no frame. Verify: Use a store fault injector that durably commits and then returns a timeout; inspect the mark, state rows, events, response, and stream. Remedy: Reconcile ambiguous commit outcomes against generation, revision, and persisted change/events before responding; add recovery or stream invalidation for the crash window instead of assuming `Fault` means nothing changed.
- **F03-3** [major] `eck/crates/crm-gateway/src/state/write.rs:297`, `eck/crates/crm-gateway/src/state/write.rs:324` - An import that commits after a view write but before its publication can leave subscribers receiving the pre-import write’s frames after the store has moved to a new generation. Trigger: Commit view generation G/revision R, then complete `replace_state` for generation H before the view writer executes `swap` and `publish`. Evidence: read-code: Publication uses the already-computed effects unconditionally after the store write returns.; read-code: The swap suppresses only an already-loaded newer generation/revision; it does not recheck the store, and publication is not conditional on generation. Verify: Pause a writer after commit, run an import, resume it, and assert that no stale pre-import frame is delivered afterward. Remedy: Coordinate imports with publication and invalidate/close affected streams on generation replacement; suppress stale publication using a store-backed generation check or a shared commit sequencer.
- **F03-4** [major] `eck/crates/crm-gateway/src/stream.rs:195`, `eck/crates/crm-gateway/src/startup.rs:462` - Event delivery has workspace scoping but no object-read authorization, so a restricted subscriber can receive flat view rows, including filter values, for an object it cannot read; the reference behavior for this case is unobserved. Trigger: A session denied read access to object O has an open stream while another caller edits a WORKSPACE view of O. Evidence: read-code: The only delivery predicate is string equality of workspace IDs; entries retain no object permissions.; read-code: A stream is registered with session ID and workspace ID only.; read-code: The observations explicitly leave views of an object the caller cannot read unsettled. Verify: Run the restricted-object stream twin described in RC4 and compare exact frames and visibility. Remedy: Settle the reference rule first; if filtering is required, retain per-subscriber readable objects and filter each event by its view’s object, with regression tests.
- **F03-5** [major] `eck/crates/crm-store/tests/state.rs:424`, `eck/crates/crm-gateway/tests/view_writes.rs:540`, `eck/docs/notes/view-editing.md:554` - The acceptance evidence does not exercise actual racing writers or unknown commit outcomes, so the central concurrency and failure claims remain unproved despite green recorded oracles. Trigger: Two gateway processes concurrently write one store, or a commit’s result is lost after the database applies it. Evidence: read-code: Stale revision and generation cases are sequential, not concurrent writers.; read-code: Movement is injected by a queued write before the tested write; there is no race or commit-outcome injection.; read-code: The live twin explicitly sends the frontend’s concurrent pairs one after another. Verify: Run real two-instance contention and durable-commit/timeout fault-injection tests, checking revisions, rows, event batches, responses, and frames. Remedy: Add those integration tests and keep them in the WP-064 acceptance suite; do not treat sequential `Moved` tests as concurrency proof.
- **F03-6** [minor] `eck/crates/crm-state/src/viewimport.rs:236`, `eck/crates/crm-import/src/state.rs:335` - REST view rows with a missing/non-string ID are silently discarded and duplicate IDs are overwritten, allowing a malformed list to pass the row-count check and produce an incomplete imported state. Trigger: A REST page contains a row without a string `id`, or two rows with the same ID, while `totalCount` equals the number of returned rows. Evidence: read-code: `filter_map` drops rows lacking a string ID and `collect` into a map collapses duplicate IDs without validation.; read-code: `totalCount` is checked against the raw vector length before this collapsing, so it does not detect either case. Verify: Feed malformed and duplicate-ID REST lists into the importer and require an error before `replace_state`. Remedy: Validate every REST row’s string UUID and reject duplicate IDs before building the keyed map.

### Prior findings

_(none)_

## Verdict: HOLD

Fragment-wrapped view mutations can bypass the native serve-or-refuse path, and an ambiguous commit failure can be reported as a refusal after the write committed, without its frames.

### Blockers

- **F03-1** `eck/crates/crm-gateway/src/state.rs:319`, `eck/crates/crm-gateway/src/state.rs:351` - A view mutation wrapped in a named or inline fragment bypasses the native view-write route, marks the stored state stale, and is forwarded instead of being served or refused by the view rule. Verify: Add named-fragment and inline-fragment `updateView` cases through `StateServing::handle` and assert native handling or named refusal, with no forward and no stale mark. Remedy: Resolve root fields through fragments before choosing the view-write route, and send every document containing a recognized view mutation through the native shape gate.
- **F03-2** `eck/crates/crm-store/src/standalone.rs:1123`, `eck/crates/crm-store/src/standalone.rs:1484`, `eck/crates/crm-gateway/src/state/write.rs:313` - A commit timeout or other ambiguous commit error is classified as `Fault`, causing a refusal with no memory swap and no frames even if the transaction actually committed; a crash or panic between commit and publication has the same lost-event window. Verify: Use a store fault injector that durably commits and then returns a timeout; inspect the mark, state rows, events, response, and stream. Remedy: Reconcile ambiguous commit outcomes against generation, revision, and persisted change/events before responding; add recovery or stream invalidation for the crash window instead of assuming `Fault` means nothing changed.

### Unproven scenarios

- Two real gateway processes racing on one SurrealDB store, including conflict retries and final event ordering.
- A timeout or transport failure after the commit was sent, and a crash/panic between commit and publication.
- An import committed in the commit-to-publish window.
- A client disconnecting at each await during a real write; code inspection shows the spawned task survives handler cancellation, but no runtime test was read.
- Reference behavior for WORKSPACE-view events to a subscriber who cannot read the view’s object.
- The unread remainder of the 157-file diff and recordings; this review covered the named write, routing, stream, state, importer, and test paths only.

### First-run checklist (observable)

- [ ] Startup logs show format 2, the expected generation/revision, view-row count, and no stale mark before any native write is accepted.
- [ ] Every accepted mutation logs one `a view write committed` with the new revision and event range, followed by `the frames of a view write published`; the subsequent state read reflects that same revision and change.
- [ ] Any `the stored state moved` retry is followed by a fresh reload/rule application and exactly one final commit/event batch; four failed attempts produce `eck_unsupported` and no commit for that request.
- [ ] A commit timeout or disconnect never yields a silent committed write: reconciliation/recovery logs establish the stored revision and either publish exactly once or force stream resynchronization; no refusal follows a discovered commit.
- [ ] A fragment-wrapped view mutation is logged as natively handled or `eck_unsupported`, with no forwarded-mutation stale mark.
- [ ] Only authorized same-workspace streams receive frames; a full subscriber channel increments `closed` for that stream alone, without delaying or failing the writer.
- [ ] No view mutation is forwarded upstream, no unexpected store fault or task panic occurs, and exit 0 is accompanied by the final store revision and event counts matching the successful mutations.
