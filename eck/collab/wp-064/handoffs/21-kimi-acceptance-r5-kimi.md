# Handoff 21 - Kimi (kimi): acceptance-r5-kimi

Date: 2026-11-24 09:13 local. Author: Kimi (kimi) (model kimi-code/k3.1-pro, effort tier in the model id), kimi-cli (version unknown).
Reviewer: kimi :: kimi-code/k3.1-pro [kimi] (provider from roster, model from roster; engine kimi (C:\Users\Dmytro\.kimi-code\bin\kimi.exe); provider fingerprint 282da20c8e15; harness kimi-cli (version unknown)).
Preflight: ok: signed in (~/.kimi-code/credentials) - Kimi Code plan (managed oauth).
Effort: nothing sent (requested high, mapping model-tier, by caps-v1: engine kimi, the tier is part of the model id; not confirmed by the provider). Consultation id: 4d8c4dba-fcb2-4dbc-af97-9da324dc6435.
Invocation: `codex-consult.ps1` (mode: new, sandbox: read-only, purpose: acceptance). Argv: `kimi -p Your brief is the file C:\Users\Dmytro\AppData\Local\Temp\codex-consult-prompt-90e393c848204fb983f730c3c904fded.txt. Read it completely first, then follow it; answer in the format it requires. --output-format stream-json -m kimi-code/k3.1-pro` (a pointer to the prompt file, inline in argv: --prompt).
Isolation: the reviewer ran in a throwaway git worktree `C:\Users\Dmytro\AppData\Local\Temp\c3-kimi-wt-801104adca6748299153d65c19aaa57b` of HEAD a46b97270e1b (removed after the run).
Parent thread: (none - new thread). Result thread: `session_70cb004b-20ec-477f-8cb5-d27a18d1aa57` (source: events).
Brief: `eck/collab/wp-064/handoffs/19-fable-acceptance-round5.md` (sha256 ff2a4938e2c6). Reviewed: a46b97270e, base a46b97270e1b79f859eec68155610a7e5ccebaa5, tree sha256 5f2e876ac27f, 0 changed files.
Bridge outcome: usable reply. Wall time: 199.6 s. Tokens: not reported by kimi.
Engine turns: 1.
Warnings: routing: no lab known for #16 grok :: grok-4.7 [grok] (its model id has no known vendor prefix) - it counts as a lab of its own; give its roster entry a "lab".
Timeout: 3600 s (the default of purpose acceptance); continuation after a timeout kill: up to 900 s. Range: `13c6b51043^1..03911f10f3` - the range changes 24 files, 5973 lines (5894 insertions, 79 deletions).
Verdict: ACCEPT - Stage 6 resolves all three round-4 findings without introducing a defect, and the fresh-base replay closes the substantive evidence gate; only non-blocking evidence and documented scope follow-ups remain. Findings: none. Structured reply (prompt-only transport): `handoffs/21-kimi-acceptance-r5-kimi.reply.json`.
Raw event stream: `handoffs/21-kimi-acceptance-r5-kimi.events.jsonl`.
Verbatim reply follows.

---

## Q1 — prior findings

- **F18-1 resolved.** `state.rs:613-629` stops ordinary-string scanning at LF/CR even after a backslash. `routing.rs:594-625` covers LF, CR, CRLF, single requests and batches, with and without upstream.
- **F18-2 resolved.** `stream.rs:462-476` checks cut and deadline before every chunk, including Comment and Next. Tests at `stream.rs:1112-1167` cover both transitions before either opening chunk. A live stream still starts normally.
- **F14-3 resolved.** The self-check exits at `view-live-twin.mjs:74-96`; `perm-lib.mjs` is dynamically imported only at `:98`. Its static imports do not import that guard.
- Round-2 and stages 4/5: F09-1, F10-2, F14-1/2, F15-1/2 and F16-1/2 are resolved. Selection validation is bounded by fragment/type/depth and rechecks cycles; stream metadata and keepalive paths recheck after liveness.
- Still open only in narrowed form: **F03-2/F04-2** post-commit process/task death before publication; **F03-4** restricted-subscriber frames containing child-filter values; **F04-5** comparison of discarded and winning server-generated IDs. F02-3 is fixed: every commit error now reconciles from the durable mark, so the free-text classifier alone cannot authorize a retry.

## Q2 — stage-6 defects

**None found.** Ordinary strings recover at every line ending; comments retain CR/LF termination; unterminated block strings consume their remaining contents; Unicode escapes do not become lexical delimiters. The opening stream guard does not suppress a live response. I also found no new false refusal or forwarding path in the batch caller.

## Q3 — evidence gate

**Substantively met:** the recorded fresh-base run is **93 equal, 0 refused, 0 forwarded, 0 different**, before further reference mutation. Caveat: it used merged stage 5 (`08038b9b9c`), not the stage-6 merge, and its raw log is external. Stage 6 does not alter replay reads, so this is a provenance follow-up, not a hold.

**Verdict: ACCEPT WITH FOLLOW-UPS. Blockers: none. New findings: none.**

I read the named handoffs, specifications, implementation and regression tests. I did not read external raw logs or the full corpus, and ran no commands under the read-only brief.

## Requested checks

- **RC1 (F04-5):** cwd `eck/`, workspace-write; extend the Moved retry fixture to capture discarded and winning server-generated IDs, then run the focused view-write test. Require response/storage/event agreement and unequal attempt IDs. Budget 15 minutes.
- **RC2 (F03-2/F04-2):** cwd `eck/`, workspace-write; inject task termination after durable commit but before swap/publish. Observe persisted revision/events, missing live frame, and correct reload. Budget 30 minutes.
- **RC3 (F03-4):** reference-and-gateway procedure, read-only except disposable views; send a filter-bearing WORKSPACE-view update while an object-restricted subscriber listens. Require exact frame/visibility parity. Budget 20 minutes.
- **RC4 (gate provenance):** cwd repository root, read-only against a running stage-6 gateway and reference; rerun `native-state-replay.mjs` with both key files. Require 93/0/0/0. Budget 15 minutes.

---

### Findings

_(none)_

### Prior findings

- F02-3 - fixed - Every commit error rereads the mark; change ID, generation and revision decide the outcome (standalone.rs:349-393,1239-1245).
- F02-4 - fixed - Caller permissions are recomputed under the writer lock on every attempt (state/write.rs:202-210).
- F02-6 - fixed - Rule 17 records identical whole frames for Admin and the restricted subscriber.
- F02-8 - fixed - Guard drop removes only a matching registration serial; the replacement test remains.
- F02-9 - fixed - Writes reject other-workspace views; import enforces one workspace, with the import key authoritative by decision.
- F02-11 - fixed - Import and stored-control decoding reject duplicate collection names.
- F02-12 - fixed - Format-2 reads require control and exact view/entity/root counts.
- F03-2 - still-open - Returned commit errors reconcile; process/task death after durability still loses live publication by documented scope.
- F03-4 - still-open - Lifecycle parity is observed, but restricted-subscriber child-filter payload parity is not.
- F03-5 - fixed - Real in-process races and injected commit outcomes cover the supported embedded architecture.
- F03-6 - fixed - REST ingestion rejects missing/non-string and duplicate IDs before replacement.
- F04-2 - still-open - Lost returned acknowledgements reconcile; the crash-to-publication gap remains.
- F04-3 - fixed - Eight concurrent store writers per revision require one winner and contiguous undoubled events.
- F04-4 - fixed - The recorded-rule fixture proves no supported mutation emits same-ID remove plus put; synthetic effects remain latent.
- F04-5 - still-open - The retry test uses an explicit ID and never compares discarded and winning generated IDs.
- F05-2 - fixed - A landed non-conflict commit error is reconciled to success and publication by change ID.
- F10-1 - fixed - Metadata rechecks cut/deadline after liveness; identity samples time after lookup.
- F10-3 - fixed - Whole-document comparison after hash-only masking preserves order and multiplicity.
- F10-4 - fixed - Overflow cuts immediately and drops queued frames.
- F11-1 - fixed - Both data and timer branches recheck after asynchronous liveness.
- F14-2 - fixed - The fallback ignores strings, block strings and comments for the reported false-refusal cases.
- F14-3 - fixed - Self-check runs and exits before the dynamically imported live guard or output setup.
- F15-1 - fixed - Keepalive rechecks cut and deadline, with barrier tests.
- F15-2 - fixed - Publish documentation now matches immediate overflow cut.
- F16-1 - fixed - Same keepalive post-liveness guard as F15-1.
- F16-2 - fixed - Same corrected overflow documentation as F15-2.
- F18-1 - fixed - Backslash no longer hides LF/CR recovery; all three line endings have routing regressions.
- F18-2 - fixed - Cut/deadline checking precedes both initial chunks and every later chunk.

## Verdict: ACCEPT

Stage 6 resolves all three round-4 findings without introducing a defect, and the fresh-base replay closes the substantive evidence gate; only non-blocking evidence and documented scope follow-ups remain.

### Blockers

- **F03-2** (prior, still-open) `eck/crates/crm-store/src/standalone.rs:1123` - A commit timeout or other ambiguous commit error is classified as `Fault`, causing a refusal with no memory swap and no frames even if the transaction actually committed; a crash or panic between commit and publication has the same lost-event window.
- **F10-1** (prior, fixed) `eck/crates/crm-gateway/src/stream.rs:473` - A queued metadata frame can enter the SSE response after its session expires or its registration is cut during an in-flight liveness check.
- **F11-1** (prior, fixed) `eck/crates/crm-gateway/src/stream.rs:485` - A stream can still emit a frame after its session is closed or expires when that transition occurs while the per-frame asynchronous liveness check is pending: `cut` is checked only before the await, the expiry deadline is no longer selected, and neither is rechecked before the frame is returned.
- **F18-1** (prior, fixed) `eck/crates/crm-gateway/src/state.rs:619` - Stage 5’s fallback scanner can miss a view mutation name after an unterminated ordinary string and send the unreadable request through ordinary upstream routing, violating invariant 1.

### Unproven scenarios

- Process or task death after durable commit but before swap/publication.
- Exact restricted-subscriber parity for frames containing child-filter values.
- Discarded versus winning server-generated IDs on a Moved retry.
- The 93/93 replay on the stage-6 binary itself; the recorded run used stage 5.
- Stage-6 browser and live-reference twin runs; their latest recorded results are from stage 4.
- Two OS processes sharing one store, import/write overlap and cross-process delivery, which are outside the supported mode.
- An injected identity-store failure during an actual stream liveness check.

### First-run checklist (observable)

- [ ] Record the stage-6 commit, executable, listening PID, port and disposable store; startup must show readable format-2 state, expected revision/counts and no stale mark.
- [ ] For malformed LF/CR/CRLF strings in single and batch requests, observe named refusal, zero forwards, zero stale marks and continued native reads; closed strings/comments must take ordinary routing.
- [ ] A live stream must emit its opening comment and empty next. After cut or expiry before either opening chunk, or during metadata/keepalive liveness, observe EOF with no further bytes; overflow must emit no queued metadata.
- [ ] The offline self-check must print four ok lines under incompatible live-target settings and leave an unusable output path untouched; a real guarded run must still stop before network or filesystem effects.
- [ ] Before mutating oracles, observe state replay totals 93 equal, 0 refused, 0 forwarded, 0 different on the identified final binary.
- [ ] Require recorded twin totals 564/358/126/80/0 with zero failed sign-ins; on the next live run require 71/71 comparisons, empty proofProblems and zero leftovers, and in browser all 12 gestures and second-session updates.
- [ ] For contention, observe one winner per revision and contiguous event sequences. For landed lost acknowledgements observe one success and one announcement; for unreadable marks observe explicit Unknown and workspace stream EOF.
