# Handoff 14 - Codex: acceptance-r3-openai

Date: 2026-11-23 10:33 local. Author: Codex (model gpt-6.2-sol, effort high), Codex CLI 0.169.0.
Reviewer: openai :: gpt-6.2-sol (provider from roster, model from roster; endpoint (default), wire_api: (default); provider fingerprint 56d97b6ece36; harness codex-cli 0.169.0).
Preflight: ok: Logged in using ChatGPT.
Effort: high sent (requested high, mapping openai, by caps-v1: builtin:openai, any model; not confirmed by the provider). Consultation id: 25455ca9-d02f-4e2e-99d7-16f86d6c1caa.
Invocation: `codex-consult.ps1` (mode: new, sandbox: read-only, purpose: acceptance). Argv: `codex exec --sandbox read-only --color never --json -m gpt-6.2-sol -c features.multi_agent=false -c agents.enabled=false -c model_reasoning_effort="high" -c model_provider="openai" -o C:\Users\Dmytro\AppData\Local\Temp\codex-consult-last-94b7d6054ff849f2ba381a0e4eb6e00b.md --output-schema C:\Users\Dmytro\.codex\c3\schemas\consult-reply.v1.json -` (prompt on stdin).
Parent thread: (none - new thread). Result thread: `01a207b8-053d-7232-a07d-1996414637c3` (source: events).
Brief: `eck/collab/wp-064/handoffs/13-fable-acceptance-round3.md` (sha256 f994135573f4). Reviewed: 83a896c3fa, base 83a896c3fa74020b640477d95e18bcfd6e7733d4, tree sha256 bde72187d7ee, 0 changed files.
Bridge outcome: usable reply. Wall time: 588.8 s. Tokens: in 1165827 (cached 1061248), out 11904, reasoning 2697.
Quota (rollout): 5h 4% until 15:24; wk 49% until Nov 29; this run 1165827 input tokens (1061248 cached) in 18 calls, max 102221 per call of 475000; sub-agents 0; sub-agents off (features.multi_agent=false, agents.enabled=false); budget 90 % of the 5-hour window.
Warnings: routing: no lab known for #16 grok :: grok-4.7 [grok] (its model id has no known vendor prefix) - it counts as a lab of its own; give its roster entry a "lab".
Timeout: 3600 s (the default of purpose acceptance); continuation after a timeout kill: up to 900 s. Range: `13c6b51043^1..13c6b51043` - the range changes 8 files, 488 lines (464 insertions, 24 deletions).
Verdict: HOLD - Stage 4 makes selection validation expand shared fragments repeatedly, leaves a heartbeat able to escape after a stream cut, and lacks the required 93/93 replay on the fresh base. Findings: 1 blocker, 0 major, 2 minor, 0 note (F14-1..F14-3, tracked in `findings.json`). Structured reply: `handoffs/14-codex-acceptance-r3-openai.reply.json`.
Raw event stream: `handoffs/14-codex-acceptance-r3-openai.events.jsonl`.
Verbatim reply follows.

---

## Q1. Round-two findings

- **F09-1 resolved.** The reported directive already failed to parse. Stage 4 closes the upstream forwarding path and pins named refusal with zero forwards and stale marks in both configurations. See `eck/crates/crm-gateway/src/state.rs:364` and `eck/crates/crm-gateway/tests/routing.rs:500`.
- **F09-2 unchanged and accepted by decision.** `CommitFault` remains compiled in. It defaults to `None`, is consumed once, and the setter search found only test callers. See `eck/crates/crm-store/src/standalone.rs:310` and `:1233`.
- **F10-1 resolved for queued metadata. F11-1 partly resolved.** The receive branch rechecks cut and expiry after `alive`, and identity samples time after the lookup. The timer branch can still emit an empty `next` or comment after a cut during its lookup. See `eck/crates/crm-gateway/src/stream.rs:489` and `:504`, and `eck/crates/crm-gateway/src/identity.rs:448`.
- **F10-2 resolved for the reported invalid selections.** Validation runs before the writer lock and rule. The ten kept cases cover the original failures plus nested fields, fragments, and `__typename`, with zero store calls or frames asserted. See `eck/crates/crm-gateway/src/state/write.rs:183` and `eck/crates/crm-gateway/tests/view_writes.rs:1208`.
- **F10-3 resolved.** I ran the extracted comparator in memory. It allowed a hash-only change and rejected reordered objects, duplicate objects, duplicate views, and a renamed collection when each accompanied a hash change. The final gate turns those rejections into proof problems and a nonzero exit. See `eck/corpus/tools/view-live-twin.mjs:304`, `:752`, and `:775`.
- **F10-4 resolved for queued metadata.** Overflow sets the evicted registration's cut flag, and the revised test requires EOF while a healthy subscriber keeps receiving frames. See `eck/crates/crm-gateway/src/stream.rs:264` and `:784`. The heartbeat gap above still applies to a timer already awaiting liveness.

## Q2. Stage-four defects

1. **Selection validation can do exponential work on shared fragments.** It tracks only the active path and revisits the same fragment for each incoming path. The existing projector deduplicates fragments. This is a new synchronous cost before caller permission computation. The reported stock runs found no refusal regression. In the checked schema, reachable view payloads are concrete objects, lists of concrete objects, or leaves. The validator unwraps lists and handles `__typename` as a leaf. I found no reachable abstract result on these mutations.
2. **The parser fallback false-refuses unrelated documents.** A mutation spelling inside a string or comment can change a parse or operation-selection failure into a local view refusal. An unreadable batch member can cause the same misclassification for the whole batch.
3. **The offline comparator check enters live setup.** `--self-check` reaches the control-target guards and output-directory creation before the fixtures.

The metadata receive branch uses the same monotonic clock as its deadline timer. I found no live-frame loss or busy loop introduced there. The retained heartbeat gap is the exception to the claimed stream invariant.

## Q3. State replay

The five old-base differences are documented as opaque hash-token drift. The fresh import and replay are an **acceptance evidence gate**, with no engine fix indicated by that drift. Overall acceptance item 4 requires unchanged oracles, and the supervisor recorded 88/93 as explained but pending final verification. Close the gate at 93 equal, zero refused, zero forwarded, and zero different before another mutating oracle changes the reference.

I read all eight changed hunks, the relevant sections of the four replies and workplan, and targeted implementation and test ranges. I did not read the full schema, corpus, test files, raw recordings, or external run reports. I ran only the isolated JavaScript comparator fixtures. Rust and full-oracle results are from the handoff.

## Requested checks

- **RC1** — `eck/`, workspace-write, one unit test. Instrument a small shared-fragment fixture and require each fragment/type pair to be validated once while a genuine cycle still receives named refusal. See finding #1.
- **RC2** — `eck/`, workspace-write, one barrier-controlled SSE test. Pause heartbeat liveness, then cut the registration or pass its deadline in separate cases, release `alive=true`, and require EOF before any bytes. See F11-1.
- **RC3** — repo root, read-only against the running fresh-base gateway and reference, one replay. Run `node eck/corpus/tools/native-state-replay.mjs --key-file <reference-key-file> --b-key-file <gateway-key-file> --gateway 127.0.0.1:3480` before mutating oracles and require `TOTAL requests 93, equal 93, refused 0, forwarded 0, different 0`.
- **RC4** — `eck/`, workspace-write, one routing test. Use the upstream stub with unreadable documents containing mutation spellings only in strings or comments, including a batch member. Require ordinary routing in both upstream configurations and no view-specific refusal. See finding #2.

---

### Findings

- **F14-1** [blocker] `eck/crates/crm-gateway/src/state/write.rs:185`, `eck/crates/crm-gateway/src/state/write.rs:423`, `eck/crates/crm-gateway/src/state/write.rs:475`, `eck/crates/crm-state/src/query.rs:232` - Stage 4 validates a shared named fragment once per expansion path, so selection validation can take exponential synchronous work in the number of fragment definitions. Trigger: A recorded-shape mutation selects through an acyclic graph of named fragments with shared descendants. Evidence: read-code: The validator runs before caller permission computation. Every spread outside the current path clones that path and schedules the fragment selection again, with no completed-fragment check.; read-code: The existing projection traversal tracks both its active stack and visited fragments.; inferred: Traversal work scales with expanded paths. A shared descendant can therefore be checked many times even when the document has few distinct selection sets. Verify: Use a bounded unit fixture with a shared fragment graph and instrument fragment visits. Verify that work scales with distinct fragment/type pairs and that cycle detection still refuses a cyclic fragment. Remedy: Track active and completed fragment/type pairs across the validation walk. Reject active cycles and reuse completed validation results.
- **F14-2** [minor] `eck/crates/crm-gateway/src/state.rs:364`, `eck/crates/crm-gateway/src/state.rs:370`, `eck/crates/crm-gateway/src/state.rs:556`, `eck/crates/crm-gateway/src/state.rs:583` - Stage 4 can wrongly classify an unrelated unreadable request or batch as a view mutation and suppress its ordinary upstream routing. Trigger: Parsing or operation selection fails and a view mutation spelling appears only inside a quoted string, block string, or comment. Evidence: read-code: The fallback feeds raw text to a scanner that extracts ASCII name-like runs without tracking strings or comments. A match causes a local named refusal in the single-request path or the whole-batch path. Verify: Add routing fixtures using the existing upstream stub and check that an unrelated diagnostic survives whether its query text contains the mutation spelling in a string or a comment. Remedy: Scan GraphQL name tokens with a tolerant lexer that handles quoted strings, escapes, block strings and comments while retaining the named refusal for actual view mutation names.
- **F14-3** [minor] `eck/corpus/tools/view-live-twin.mjs:51`, `eck/corpus/tools/view-live-twin.mjs:64`, `eck/corpus/tools/view-live-twin.mjs:66`, `eck/corpus/tools/view-live-twin.mjs:320` - The offline `--self-check` can fail on live target configuration or output-directory permissions before it runs any comparator fixture. Trigger: Run `--self-check` with a control target rejected by the live guards or with an unavailable output directory. Evidence: read-code: Self-check bypasses the API-key requirement, but the live target checks and `mkdirSync` run before the fixture branch. Verify: Run the self-check with an output path the process cannot create. The fixed tool should print all four fixture results and leave the path untouched. Remedy: Dispatch to the comparator fixtures before target validation and output setup.

### Prior findings

- F02-3 - fixed - Commit errors go through a mark reread under the store lock. A matching change ID lands once, an unchanged mark can confirm no commit, and an unreadable mark yields Unknown. The conflict classifier uses the typed SDK error.
- F02-4 - fixed - The writer lock precedes caller computation on every attempt. The gateway test revokes VIEWS between attempts and asserts that the second attempt makes no store write.
- F02-6 - fixed - Rule 17 records the expected workspace-wide delivery for a WORKSPACE view on a restricted object, with three whole frames identical for Admin and the restricted subscriber.
- F02-8 - fixed - The guard's unregister path compares registration serials, so dropping the evicted guard cannot unregister a replacement with the same stream ID.
- F02-9 - still-open - The explicit foreign-view mutation is refused and mixed-workspace imports fail. A consistently foreign import cannot be checked against a separately authenticated target workspace. The supervisor accepted the import key's workspace as authoritative.
- F02-11 - fixed - The importer and the stored-control decoder reject repeated collection names.
- F02-12 - fixed - Format-2 load rejects missing control and mismatches between the mark counts and decoded views, entities, or roots.
- F03-2 - still-open - Returned commit errors reconcile by change ID. A process or task that stops after durability and before publication can still lose the live announcement. This remains the documented scope limitation.
- F03-4 - still-open - Rule 17 settles workspace-wide delivery for the recorded WORKSPACE view lifecycle. The cited run created, renamed, and destroyed the view, leaving the original claim about child-filter values unverified.
- F03-5 - fixed - The supported embedded deployment has a concurrent store test, a concurrent gateway test, and commit-outcome injection. Two processes writing one shared store remain outside the supported deployment.
- F03-6 - fixed - The importer propagates `ingest_rest` errors for missing or non-string IDs and IDs repeated in the accumulated list before state replacement.
- F04-2 - still-open - The readable-mark acknowledgement case is reconciled. Post-commit process or task death still leaves a publication gap, and unreadable-mark Unknown still gives no general retry deduplication.
- F04-3 - fixed - The kept store test spawns eight callers per revision across five revisions and asserts one winner, Moved for losers, and contiguous undoubled event sequencing.
- F04-4 - fixed - For the supported rules, removal paths either only remove or replace groups with freshly generated IDs. The recorded-rule test asserts no overlapping remove and put. `apply_effects` still has the latent behavior for synthetic overlapping effects.
- F04-5 - still-open - The new Moved test covers createView landing once with matching response, storage and publication IDs. It supplies the view ID, so it does not assert that a server-generated ID from the winning attempt differs from the discarded attempt's ID.
- F05-2 - fixed - A returned transport or other commit error with a readable mark now reconciles. If the mark contains this change ID the gateway answers and publishes once. The unreadable-mark case is explicitly Unknown.
- F10-1 - fixed - Queued metadata gets the post-await cut and deadline checks and fresh identity time. This is the dequeued metadata case exercised by both new barrier tests.
- F10-2 - fixed - The reported malformed selections reach named refusal before rule execution, with covered nested cases and zero store calls or frames.
- F10-3 - fixed - Whole-document equality after masking hash values catches both original drift examples. The extracted comparator rejected both in a read-only run.
- F10-4 - fixed - Overflow sets cut during eviction. The queued metadata path now ends without draining, including after a later workspace invalidation.
- F11-1 - still-open - The dequeued metadata case is fixed. The round-two reply also identified the timer branch. At stream.rs:504 it still returns a heartbeat after `alive` without rechecking cut or deadline. A pending lookup can also delay EOF until it completes.

## Verdict: HOLD

Stage 4 makes selection validation expand shared fragments repeatedly, leaves a heartbeat able to escape after a stream cut, and lacks the required 93/93 replay on the fresh base.

### Blockers

- **F14-1** `eck/crates/crm-gateway/src/state/write.rs:185`, `eck/crates/crm-gateway/src/state/write.rs:423`, `eck/crates/crm-gateway/src/state/write.rs:475`, `eck/crates/crm-state/src/query.rs:232` - Stage 4 validates a shared named fragment once per expansion path, so selection validation can take exponential synchronous work in the number of fragment definitions. Verify: Use a bounded unit fixture with a shared fragment graph and instrument fragment visits. Verify that work scales with distinct fragment/type pairs and that cycle detection still refuses a cyclic fragment. Remedy: Track active and completed fragment/type pairs across the validation walk. Reject active cycles and reuse completed validation results.
- **F03-2** (prior, still-open) `eck/crates/crm-store/src/standalone.rs:1123` - A commit timeout or other ambiguous commit error is classified as `Fault`, causing a refusal with no memory swap and no frames even if the transaction actually committed; a crash or panic between commit and publication has the same lost-event window.
- **F10-1** (prior, fixed) `eck/crates/crm-gateway/src/stream.rs:473` - A queued metadata frame can enter the SSE response after its session expires or its registration is cut during an in-flight liveness check.
- **F10-2** (prior, fixed) `eck/crates/crm-gateway/src/state/write.rs:175` - The observed-document gate and response projector can commit a mutation whose GraphQL selection fails validation.
- **F11-1** (prior, still-open) `eck/crates/crm-gateway/src/stream.rs:485` - A stream can still emit a frame after its session is closed or expires when that transition occurs while the per-frame asynchronous liveness check is pending: `cut` is checked only before the await, the expiry deadline is no longer selected, and neither is rechecked before the frame is returned.

### Unproven scenarios

- Fresh-base state replay at 93/93. The documented old-base result is 88/93 with five hash-value differences.
- Heartbeat EOF when sign-out, overflow, workspace invalidation, or expiry occurs during a timer-triggered liveness lookup.
- Bounded validation cost for shared fragment graphs after remediation.
- Exact reference parity for child-filter values sent to a same-workspace subscriber denied object reads. The cited recording covers the view lifecycle.
- A Moved retry that compares the discarded and winning server-generated IDs.
- Post-commit process or task death before publication, cross-process event delivery, and import/write overlap in a shared store.

### First-run checklist (observable)

- [ ] Identify the tested commit and gateway binary in the run record. Use a checkout-specific or freshly cleaned Cargo target and record the passing routing, view-write, stream, and store test names.
- [ ] Observe named refusal in both upstream configurations for the covered unreadable view mutations. Require zero forwards and stale marks for those requests. For invalid response selections, require zero store calls, no frame, and unchanged view state.
- [ ] Observe shared-fragment validation visiting each fragment/type pair once, with cycle refusal. Observe ordinary routing for mutation spellings inside string and comment fixtures.
- [ ] Observe EOF with zero further bytes for both paused metadata and paused heartbeat cases after cut or expiry. After overflow, confirm no queued frames on the evicted body and continued delivery on a healthy stream.
- [ ] Observe one successful revision per contention round, Moved for losing attempts, and contiguous events. For a landed commit with a lost acknowledgement, observe the matching mark change ID, one successful response, and one announcement. For unreadable-mark Unknown, observe explicit uncertainty and stream closure.
- [ ] Require four successful comparator self-check cases. For the recorded twin, require 564 / 358 / 126 / 80 / 0. For the browser, require 12 gestures, all 13 stock mutations served, and second-session updates without reload.
- [ ] At the live twin, require 71/71, 156 events, baseline 0/38 different, empty proofProblems, zero leftover views on both sides, and only documented hash-value drift in the final key and Admin reads.
- [ ] Before the mutating oracles run, read the fresh-base replay totals and require 93 equal, zero refused, zero forwarded, and zero different. The tool's exit condition checks differences alone.
