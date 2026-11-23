# Handoff 10 - Codex: acceptance-r2-openai

Date: 2026-11-23 03:57 local. Author: Codex (model gpt-6.2-sol, effort high), Codex CLI 0.169.0.
Reviewer: openai :: gpt-6.2-sol (provider from roster, model from roster; endpoint (default), wire_api: (default); provider fingerprint 56d97b6ece36; harness codex-cli 0.169.0).
Preflight: ok: Logged in using ChatGPT.
Effort: high sent (requested high, mapping openai, by caps-v1: builtin:openai, any model; not confirmed by the provider). Consultation id: 82e99fbb-de03-4ab9-b4a6-bf936ece5d93.
Invocation: `codex-consult.ps1` (mode: new, sandbox: read-only, purpose: acceptance). Argv: `codex exec --sandbox read-only --color never --json -m gpt-6.2-sol -c features.multi_agent=false -c agents.enabled=false -c model_reasoning_effort="high" -c model_provider="openai" -o C:\Users\Dmytro\AppData\Local\Temp\codex-consult-last-ecc036f8cd234198999e91f497b4b792.md --output-schema C:\Users\Dmytro\.codex\c3\schemas\consult-reply.v1.json -` (prompt on stdin).
Parent thread: (none - new thread). Result thread: `01a20643-f829-7143-ac6d-a4bf52317069` (source: events).
Brief: `eck/collab/wp-064/handoffs/06-fable-acceptance-round2.md` (sha256 5501624a5dff). Reviewed: 0f96001625, base 0f96001625bbc5c9b61ff219b37ff70ba0f61097, tree sha256 bf90b2e2e1a9, 0 changed files.
Bridge outcome: usable reply. Wall time: 1204.1 s. Tokens: in 7787373 (cached 7654144), out 16275, reasoning 3464.
Quota (rollout): 5h 53% until 04:13; wk 35% until Nov 29; this run 7787373 input tokens (7654144 cached) in 91 calls, max 120843 per call of 475000; sub-agents 0; sub-agents off (features.multi_agent=false, agents.enabled=false); budget 90 % of the 5-hour window.
Timeout: 3600 s (the default of purpose acceptance); continuation after a timeout kill: up to 900 s. Range: `2982118be8^1..2982118be8` - the range changes 37 files, 4166 lines (4004 insertions, 162 deletions).
Verdict: HOLD - Invalid GraphQL selections can still commit view writes, stream cuts can miss a frame already awaiting liveness, and the live twin can accept non-hash metadata drift. Findings: 2 blocker, 2 major, 0 minor, 0 note (F10-1..F10-4, tracked in `findings.json`). Structured reply: `handoffs/10-codex-acceptance-r2-openai.reply.json`.
Raw event stream: `handoffs/10-codex-acceptance-r2-openai.events.jsonl`.
Verbatim reply follows.

---

## Q1. Round-one findings

- **F02-1 fixed.** Resolved fragment roots and view-write batches reach named refusal without forwarding or marking stale.
- **F02-2 partly resolved.** The gate checks recorded variable types and argument bindings. Invalid response selections can still commit. See `eck/crates/crm-gateway/src/state/write.rs:175,404,415` and finding #2.
- **F02-3 fixed for the embedded deployment.** Every returned commit error goes through a durable mark reread under the store lock. A conflict message alone cannot authorize a commit retry.
- **F02-4 fixed for the embedded deployment.** Each attempt takes the writer lock and recomputes permissions, including after `Moved`.
- **F02-5 deferred.** An overlapping import would still be unsafe between commit and publication at `eck/crates/crm-gateway/src/state/write.rs:285–289`. The supported embedded deployment excludes the second process.
- **F02-6 fixed by observation.** I compared the kept Admin and restricted-reader recordings. Their four frames match apart from capture timestamps, including all three view events. The accompanying reads show the restricted reader can see the WORKSPACE view.
- **F02-7 partly resolved.** A session that has already ended is caught by the per-frame check. A cut or expiry during that check can still let the selected frame reach the response body. See `eck/crates/crm-gateway/src/stream.rs:473–512` and finding #1.
- **F02-8 fixed.** The drop path compares registration serials.
- **F02-9 partly resolved.** The rule refuses an explicitly foreign target. The importer compares rows with one another, so it accepts a consistently foreign snapshot and cannot verify ownership against the intended workspace. See `eck/crates/crm-state/src/viewimport.rs:315–330` and `eck/crates/crm-views/src/apply.rs:163–172`.
- **F02-10 partly resolved.** The final gate catches missing listings, thrown reads and visible unexpected differences. I ran a read-only fixture against the comparator and confirmed it labels an object-list reorder and a duplicate object row plus a hash change as expected. See `eck/corpus/tools/view-live-twin.mjs:300–307` and finding #3.
- **F02-11 and F02-12 fixed.** Duplicate hash names, missing format-2 control and mark count mismatches are rejected.

## Q2. Stage 3 defects

The owned writer guard releases on early return or task unwind. Once spawned, commit and publication can finish after HTTP disconnect. A child panic still returns a generic refusal at `eck/crates/crm-gateway/src/state/write.rs:304–308`, leaving the acknowledged post-commit interruption window if it panics after durability. The mark reread correctly separates the inspected embedded commit paths. In a future shared store, a different last change cannot prove this attempt aborted.

The recorded browser run served all 13 stock mutations it exercised. Finding #2 is a remaining validation blocker. The exact F09-1 directive syntax still needs an end-to-end parser and dispatch check. The stream changes introduced the in-flight cut race and leave overflow-evicted bodies beyond the reach of workspace invalidation (findings #1 and #4). An identity-store read failure closing a live session is the documented fail-closed behavior. The new final-proof gate also introduced the false pass in finding #3.

## Q3. CommitFault

Acceptable as shipped. The seam defaults to `None`, is consumed once, and the source search found only integration-test callers of the setter. Compiling it out is optional hygiene.

## Q4. Deferred scope and acceptance

Process-death SSE replay, cross-process delivery and shared-store import coordination are follow-ups for the supported embedded deployment. The two runtime blockers and the incomplete oracle evidence hold this package. The recorded state replay is 88/93. The five opaque-token differences have a plausible explanation. The stage 3 specification still requires the unchanged oracle result.

I reviewed selected hunks and line ranges, compared the restricted-reader recordings and ran the isolated comparator fixture. I did not rebuild or run the Rust tests or full oracles. I did not exhaustively read the generated rules, derivation and observation scripts, raw recordings, full test bodies or remaining diff hunks. The external run reports were outside scope.

## Requested checks

- **RC1** — `eck/`, workspace-write, 15 minutes. Run a barrier-controlled stream test that pauses a queued frame inside `alive`, then separately cuts its registration and advances expiry. Both cases must end without a metadata frame. See findings #1 and #4.
- **RC2** — `eck/`, workspace-write, 15 minutes. Run the gateway document fixtures with an invalid response selection and the F09-1 variable-definition directive. Record parser outcome, named refusal, zero forwards, zero writes and zero frames.
- **RC3** — `eck/`, workspace-write, one fresh import and replay. Import after the last reference metadata write and run `native-state-replay.mjs` before any mutating oracle. Require 93 equal, zero refused, zero forwarded and zero different.

---

### Findings

- **F10-1** [blocker] `eck/crates/crm-gateway/src/stream.rs:473`, `eck/crates/crm-gateway/src/stream.rs:485`, `eck/crates/crm-gateway/src/stream.rs:512`, `eck/crates/crm-gateway/src/identity.rs:449` - A queued metadata frame can enter the SSE response after its session expires or its registration is cut during an in-flight liveness check. Trigger: The receiver branch selects a frame while live, the asynchronous liveness check is pending when the cut or expiry occurs, and the check resumes with its earlier live result. Evidence: read-code: The receiver branch tests the cut flag before awaiting liveness. After selection it no longer races the deadline, and a true result yields the frame without rechecking the cut or deadline.; read-code: The liveness method samples time before awaiting the session lookup and compares expiry against that earlier sample.; inferred: An expiry during the lookup can leave its result true, and a cut can take effect after the only cut read. Verify: Use a barrier-controlled liveness future. Pause it after a frame is dequeued, then test a cut and an elapsed deadline separately. Release the future with a true result and require EOF without the frame. Remedy: Keep cancellation and expiry active during liveness I/O, sample time after the identity lookup and recheck the cut and deadline at the response-body handoff. Supersedes: F02-7.
- **F10-2** [blocker] `eck/crates/crm-gateway/src/state/write.rs:175`, `eck/crates/crm-gateway/src/state/write.rs:252`, `eck/crates/crm-gateway/src/state/write.rs:404`, `eck/crates/crm-gateway/src/state/write.rs:415`, `eck/contract/v2.59.3/schema/metadata.graphql:3540` - The observed-document gate and response projector can commit a mutation whose GraphQL selection fails validation. Trigger: An otherwise recorded view update with valid bindings and inputs omits the selection set on its composite result, or adds a child selection to a scalar result field. Evidence: read-code: The gate validates the root and its bindings. It permits an empty result selection. The projector returns an empty object for an object with no collected fields and returns scalars without checking their selections.; read-code: The checked-in schema declares updateView as returning View! and declares scalar fields on View.; inferred: Projection succeeds for these invalid selection shapes, so an otherwise valid update can reach the commit task. Verify: Add one composite-without-selection fixture and one scalar-with-subselection fixture to the existing document gate test. Require validation or named refusal and no store change or frame. Remedy: Validate the response selection against the schema before applying the rule. Require selections for composites and reject them for scalars, including through nested fragments. Supersedes: F02-2.
- **F10-3** [major] `eck/corpus/tools/view-live-twin.mjs:306`, `eck/corpus/tools/view-live-twin.mjs:721`, `eck/corpus/tools/view-writes-lib.mjs:154` - The live twin can classify unexpected FindMinimalMetadata drift as an allowed hash-token change and exit zero. Trigger: Final objectMetadataItems are reordered, or contain a duplicate identical row while a collection hash also changes. Evidence: ran-command: Reordering objectMetadataItems returned same=false, expected=true, differences=0. Duplicating an object row and changing a hash returned same=false, expected=true, with only the hash path reported.; read-code: The gate adds only differences without the expected flag to proofProblems. The exit expression has no independent check for these ignored changes. Verify: Feed both fixture pairs through the final proof gate with all other checks green. Each must generate a proof problem and a nonzero exit. Remedy: Compare complete snapshots after masking only allowed hash values, with explicit path-specific ordering rules and duplicate-ID rejection. Use the path diff for diagnostics. Supersedes: F02-10.
- **F10-4** [major] `eck/crates/crm-gateway/src/stream.rs:219`, `eck/crates/crm-gateway/src/stream.rs:265`, `eck/crates/crm-gateway/src/state/write.rs:296`, `eck/crates/crm-gateway/src/state/write.rs:332` - An unknown-outcome write reports that every workspace stream was closed, but a previously overflow-evicted stream can still deliver queued frames. Trigger: A live subscriber's queue overflows and its registration is removed while its response retains queued frames. A later write returns Unknown before that response drains. Evidence: read-code: Overflow removes the registration without setting its cut flag, and the kept overflow test expects queued frames to drain. Workspace close cuts only entries still in the registry.; read-code: The Unknown path relies on close_workspace for invalidation and tells the client every event stream of that workspace was closed. Verify: Overflow a stream without polling its remaining body, trigger a workspace Unknown outcome, then poll the evicted response. Require EOF before any queued metadata. Remedy: Set the cut flag on overflow removal or make workspace invalidation reach draining bodies until their guards drop.

### Prior findings

- F02-1 - fixed - Resolved roots and JSON batches are classified before the stale-and-forward path.
- F02-2 - still-open - Bindings and declarations are fixed. Finding #2 narrows the residual to response selection validation.
- F02-3 - fixed - Every commit error reconciles against the durable mark in the supported embedded deployment.
- F02-4 - fixed - Caller permissions are recomputed under the writer lock on each attempt.
- F02-5 - still-open - Deferred shared-store scenario. Embedded store exclusivity is reported to exclude the trigger today.
- F02-6 - fixed - Restricted-reader and Admin recordings match structurally apart from capture timestamps for the observed WORKSPACE view.
- F02-7 - still-open - Checks cover an already-ended session. Finding #1 covers a frame already inside the asynchronous check.
- F02-8 - fixed - A guard only removes an entry with its own registration serial.
- F02-9 - still-open - The write guard rejects an explicitly foreign target. Import enforces row agreement without an expected workspace ID.
- F02-10 - still-open - Missing reads and visible unexpected diffs fail. Finding #3 identifies non-hash drift the new comparator can mask.
- F02-11 - fixed - Both import and stored control decoding reject duplicate collection names.
- F02-12 - fixed - Format 2 requires control and verifies decoded counts against the mark.
- F03-1 - fixed - Named and inline mutation root fragments reach native refusal before forwarding.
- F03-2 - still-open - Returned commit errors reconcile. Interruption between durability and publication still loses delivery and is documented.
- F03-3 - still-open - Deferred until a shared store can overlap import with a running gateway.
- F03-4 - fixed - The kept reference recordings establish workspace-visible delivery to the object-restricted subscriber for the tested view.
- F03-5 - still-open - Kept tests cover concurrent tasks and injected commit outcomes. Two gateway processes and real SDK acknowledgement loss remain unexercised.
- F03-6 - fixed - The production importer already calls ingest_rest, which rejects missing or non-string IDs and duplicate IDs before replacing state.
- F04-1 - fixed - Recognized fragment and batch view writes are refused without setting a stale mark.
- F04-2 - still-open - The returned-error path reconciles and preserves the single commit. Process or task interruption after durability remains a publication gap.
- F04-3 - fixed - The kept test spawns eight concurrent callers of one embedded store per revision and checks for one winner.
- F04-4 - fixed - The adopted reachability check covers every recorded case and singular-to-plural equivalents. The underlying behavior for a future overlapping effect remains unchanged.
- F04-5 - fixed - The kept createView retry test checks the second attempt and the answer's stored IDs.
- F05-1 - fixed - Fragment recognition precedes native document refusal, and no-upstream marking is gated separately.
- F05-2 - fixed - A returned post-durability error with the matching change ID reaches the normal success, swap and publish path.
- F05-3 - fixed - The no-upstream branch returns before a stale-mark write for unreadable and batch bodies.
- F09-1 - not-checked - The AST shape checker has no explicit variable-definition directive check. Whether the pinned parser accepts the exact syntax and which dispatch path follows were not exercised.
- F09-2 - still-open - The production seam is still compiled in. A source search found setter calls only in integration tests, so it is acceptable as shipped.

## Verdict: HOLD

Invalid GraphQL selections can still commit view writes, stream cuts can miss a frame already awaiting liveness, and the live twin can accept non-hash metadata drift.

### Blockers

- **F10-1** `eck/crates/crm-gateway/src/stream.rs:473`, `eck/crates/crm-gateway/src/stream.rs:485`, `eck/crates/crm-gateway/src/stream.rs:512`, `eck/crates/crm-gateway/src/identity.rs:449` - A queued metadata frame can enter the SSE response after its session expires or its registration is cut during an in-flight liveness check. Verify: Use a barrier-controlled liveness future. Pause it after a frame is dequeued, then test a cut and an elapsed deadline separately. Release the future with a true result and require EOF without the frame. Remedy: Keep cancellation and expiry active during liveness I/O, sample time after the identity lookup and recheck the cut and deadline at the response-body handoff.
- **F10-2** `eck/crates/crm-gateway/src/state/write.rs:175`, `eck/crates/crm-gateway/src/state/write.rs:252`, `eck/crates/crm-gateway/src/state/write.rs:404`, `eck/crates/crm-gateway/src/state/write.rs:415`, `eck/contract/v2.59.3/schema/metadata.graphql:3540` - The observed-document gate and response projector can commit a mutation whose GraphQL selection fails validation. Verify: Add one composite-without-selection fixture and one scalar-with-subselection fixture to the existing document gate test. Require validation or named refusal and no store change or frame. Remedy: Validate the response selection against the schema before applying the rule. Require selections for composites and reject them for scalars, including through nested fragments.
- **F02-1** (prior, fixed) `eck/crates/crm-gateway/src/state.rs:299` - Fragment-wrapped view mutations and JSON batches can escape the native serve-or-refuse gate, mark local state stale, and reach a configured upstream.
- **F02-2** (prior, still-open) `eck/crates/crm-gateway/src/state/write.rs:188` - Native mutation execution can commit a write whose GraphQL document fails validation. Resolver inputs come from matching variable names even when the document omits their argument bindings.
- **F03-1** (prior, fixed) `eck/crates/crm-gateway/src/state.rs:319` - A view mutation wrapped in a named or inline fragment bypasses the native view-write route, marks the stored state stale, and is forwarded instead of being served or refused by the view rule.
- **F03-2** (prior, still-open) `eck/crates/crm-store/src/standalone.rs:1123` - A commit timeout or other ambiguous commit error is classified as `Fault`, causing a refusal with no memory swap and no frames even if the transaction actually committed; a crash or panic between commit and publication has the same lost-event window.
- **F04-1** (prior, fixed) `eck/crates/crm-gateway/src/state.rs:323` - A view mutation wrapped in a top-level fragment spread or inline fragment, or sent in a batched JSON array, is not detected as a view write: handle() marks the stored state stale and forwards it. With an upstream configured the reference executes the view mutation (breaking 'never forwarded - the reference is not to learn of it'); without one the client gets a named refusal but the stale mark persists, so every later native state read is wrongly refused until re-import. This breaks invariant 5 and write.rs's own rule that a refusal which changed nothing is no reason to mark the state stale.
- **F05-1** (prior, fixed) `eck/crates/crm-gateway/src/state.rs:319` - A mutation whose root selection is a fragment spread or an inline fragment containing a view mutation never enters view_write. handle collects only Selection::Field names, so the Option collect fails, collect_fields still resolves updateView, and the handler marks the workspace state stale and returns Forward. With no upstream, forward then refuses, after the stale mark is stored, and later native reads and view writes stay refused until a new import.
- **F11-1** (prior, not-checked) `eck/crates/crm-gateway/src/stream.rs:485` - A stream can still emit a frame after its session is closed or expires when that transition occurs while the per-frame asynchronous liveness check is pending: `cut` is checked only before the await, the expiry deadline is no longer selected, and neither is rechecked before the frame is returned.

### Unproven scenarios

- Full state replay against a fresh, synchronized reference import. The recorded result is 88/93 with five hash-token differences.
- End-to-end treatment of a directive on a variable definition by the pinned parser, native route and configured-upstream route.
- Actual SDK acknowledgement loss and cancellation during real gateway commit or publication. Checked-in tests inject commit outcomes.
- Shared-store import overlap, two gateway processes on one store, cross-process SSE delivery, and recovery of a live announcement after process death.
- Full stock frontend operation corpus beyond the 13 mutations in the recorded browser run, plus restricted-reader event payloads beyond the three recorded WORKSPACE view operations.

### First-run checklist (observable)

- [ ] On the final build, observe the named routing, document, retry, reconciliation and stream regressions pass. For refused fragment, batch and invalid-document fixtures, require printed zero forwards, zero state writes, zero emitted frames and an unchanged mark.
- [ ] For injected abort, landed acknowledgement loss including a reported conflict, and unreadable reread, observe three distinct outcomes. Require respectively no durable delta, one revision and one published batch, and explicit unknown with affected streams at EOF. For concurrent writes require contiguous revisions and event sequence numbers and stored IDs matching each answer.
- [ ] Observe zero metadata frames after the in-flight cut and expiry barriers, EOF after an unknown outcome even for an evicted response still holding frames, and continued delivery to an unaffected session.
- [ ] Before any mutating oracle, observe state replay at 93 equal with zero refused, forwarded or different. Require the recorded replay and offline twin to print their full buckets, including 390/92/2 for record replay, 564/358/126/80/0 for the twin and 4,645/2,658/0 for the store-call net.
- [ ] For the live twin, require four complete 19-slot final comparisons across both sides and callers, proofProblems empty, zero leftover or soft-deleted test views, baseline 38 with zero different, and 71/71 answers, hash moves, read checkpoints and frames. The negative comparator fixtures must print a proof problem and fail.
- [ ] Observe all 12 browser gestures pass across two sessions without reload, all 13 stock mutations answered and the second session receiving the expected changes. Require successful fmt, clippy, fork guard and secret scan output.
