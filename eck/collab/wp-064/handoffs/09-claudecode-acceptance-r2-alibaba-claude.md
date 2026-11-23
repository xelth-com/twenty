# Handoff 09 - Claude (claude): acceptance-r2-alibaba-claude

Date: 2026-11-23 03:21 local. Author: Claude (claude) (model qwen4-max, effort high), claude-cli 2.1.330.
Reviewer: alibaba-claude :: qwen4-max [claude] (provider from roster, model from roster; engine claude (C:\users\dmytro\.local\bin\claude.exe), endpoint https://token-plan.ap-southeast-1.maas.aliyuncs.com/apps/anthropic (token from env ALIBABA_API_KEY); provider fingerprint 062ad8f461b5; harness claude-cli 2.1.330).
Preflight: ok: env ALIBABA_API_KEY set.
Effort: high sent (requested high, mapping claude-v1, by caps-v1: engine:claude, any model; not confirmed by the provider). Consultation id: 86ebaf8f-d198-4ba4-9c6a-b2e7a1226091.
Invocation: `codex-consult.ps1` (mode: fork, sandbox: read-only, purpose: acceptance). Argv: `claude -p --output-format stream-json --verbose --restricted --strict-mcp-config --disable-slash-commands --tools Read,Grep,Glob --permission-mode dontAsk --model qwen4-max --effort high --json-schema "{"$schema":"http://json-schema.org/draft-07/schema#","title":"codex-consult reply v1","type":"object","additionalProperties":false,"required":["schema_version","verdict","verdict_reason","reply_markdown","findings","prior_findings","unproven","first_run_checklist"],"properties":{"schema_version":{"type":"string","enum":["1"]},"verdict":{"type":"string","enum":["ACCEPT","HOLD","REJECT","ADVISE"]},"verdict_reason":{"type":"string"},"reply_markdown":{"type":"string"},"findings":{"type":"array","items":{"type":"object","additionalProperties":false,"required":["severity","locations","claim","trigger","evidence","verification","remedy","supersedes"],"properties":{"severity":{"type":"string","enum":["blocker","major","minor","note"]},"locations":{"type":"array","items":{"type":"object","additionalProperties":false,"required":["path","line"],"properties":{"path":{"type":"string"},"line":{"type":["integer","null"]}}}},"claim":{"type":"string"},"trigger":{"type":"string"},"evidence":{"type":"array","items":{"type":"object","additionalProperties":false,"required":["kind","reference","observation"],"properties":{"kind":{"type":"string","enum":["read-code","ran-command","inferred","assumed"]},"reference":{"type":"string"},"observation":{"type":"string"}}}},"verification":{"type":"string"},"remedy":{"type":"string"},"supersedes":{"type":"array","items":{"type":"string"}}}}},"prior_findings":{"type":"array","items":{"type":"object","additionalProperties":false,"required":["id","status","note"],"properties":{"id":{"type":"string"},"status":{"type":"string","enum":["fixed","still-open","not-checked","unknown-id"]},"note":{"type":"string"}}}},"unproven":{"type":"array","items":{"type":"string"}},"first_run_checklist":{"type":"array","items":{"type":"string"}}}}" --resume 672249b4-c7d9-46de-8d03-e25c3c1239fa --fork-session` (prompt on stdin).
Parent thread: `672249b4-c7d9-46de-8d03-e25c3c1239fa`. Result thread: `2cd249d8-0dce-4261-9bc9-f8c19d879c76` (source: events).
Brief: `eck/collab/wp-064/handoffs/06-fable-acceptance-round2.md` (sha256 5501624a5dff). Reviewed: 0f96001625, base 0f96001625bbc5c9b61ff219b37ff70ba0f61097, tree sha256 bf90b2e2e1a9, 0 changed files.
Bridge outcome: usable reply. Wall time: 599.1 s. Tokens: in 4974415 (cached 4808049), out 22900, reasoning 0.
Engine turns: 1 (claude -p, auth endpoint; model qwen4-max; init tools Glob, Grep, Read, StructuredOutput; permission denials 0).
Timeout: 3600 s (the default of purpose acceptance); continuation after a timeout kill: up to 900 s. Range: `2982118be8^1..2982118be8` - the range changes 37 files, 4166 lines (4004 insertions, 162 deletions).
Verdict: ACCEPT - All five of my round-1 findings are resolved with kept failing-then-passing tests, the panel's other findings are fixed or decided (M), and stage 3 introduces only one minor crafted-shape gap (a directive on a variable definition is served though the reference rejects it) plus an explained oracle token drift — neither blocks acceptance. Findings: 0 blocker, 0 major, 1 minor, 1 note (F09-1..F09-2, tracked in `findings.json`). Structured reply: `handoffs/09-claudecode-acceptance-r2-alibaba-claude.reply.json`.
Raw event stream: `handoffs/09-claudecode-acceptance-r2-alibaba-claude.events.jsonl`.
Verbatim reply follows.

---

# WP-064 acceptance round 2 — ACCEPT (with follow-ups)

Stage 3 resolves my round-1 findings and the panel's, each from a test seen to fail first. One minor new gap (finding #1) and the explained state-replay drift are follow-ups, not blockers.

## Q1 — my round-1 findings
- **F04-1 (fragment/batch escape + stale poison): resolved.** `forward_marked` refuses by name before any write when `Upstream::None` (`state.rs:293-307`); roots are resolved through named/inline fragments (`resolved_roots`, `state.rs:516-539`) and a view mutation found there goes native and is refused (`in_fragment`, `write.rs:134-139`); a batch holding a view mutation is refused whole (`state.rs:340-352`). Tests `routing.rs:352,378,412,435,467` run with and without an upstream and assert 0 forwards, 0 stale marks, state still served.
- **F04-2 (unknown commit outcome): resolved.** Each change carries an id written into the mark in the same statement (`standalone.rs:648-650`); after **any** commit error `reconcile` re-reads the mark under the write lock: id present → landed `Ok`; mark as expected → nothing landed (`Moved` only if the commit said conflict); moved → `Moved`; unreadable → `Unknown` (`standalone.rs:353-394,1239-1245`). `Unknown` drops the in-memory state and closes the workspace's streams (`write.rs:291-298,329-334`). Test `state.rs:634` covers all five faults incl. `ConflictAfterCommit`; `view_writes.rs:803,1160`.
- **F04-3 (no race test): resolved.** `many_writers_on_one_mark_one_winner_per_revision` (`state.rs:732`): 5 rounds × 8 concurrent tasks, one winner per revision, contiguous undoubled sequences; `two_view_writes_at_once…` (`view_writes.rs:934`) races a rename and a createView through `handle`, frames in commit order.
- **F04-4 (remove+put moves ord): resolved by proof.** `no_rule_removes_a_row_and_puts_it_again_in_one_write` (`clauses.rs:1400`) over every recorded case (and each singular via its plural): no rule emits it. The latent `apply_effects` path stays but is proven unreachable.
- **F04-5 (createView Moved retry untested): resolved.** `a_create_view_whose_state_moved_is_made_again_once` (`view_writes.rs:1016`): lands once with the asked id, announced once.

The panel's other ids are reported in `prior_findings`; F02-5/F03-3 (import overlapping a write) are **not built, by decision** (group M): a second process cannot open the embedded store while a gateway holds it (a run gave os error 33, `state.md:21`).

## Q2 — did stage 3 introduce a defect?
- **Lock owned by a spawned task:** sound. Early returns drop the `OwnedMutexGuard`; the commit path moves it into the task that is awaited (`write.rs:185,283-303`), so it is held through commit/swap/publish and released on every path incl. panic. No nested `writing` acquisition, no deadlock; a refusal (rule or projection) returns before the spawn, so no write survives a refusal.
- **`reconcile`:** correct on every branch I read; "landed" requires the change's own id in the mark, "nothing landed" requires generation **and** revision as expected. The `Moved`-after-landed branch cannot occur while one process holds the write lock (recorded unexercised, `notes:791`).
- **`observed_document`:** one gap — **directives on a variable definition are not checked** (`write.rs:516-531` compares name/type/default only). `mutation ($id: String! @skip(if: true), …) { updateView(id: $id, …) }` passes the shape check and is served and committed, though the reference rejects it at validation. Finding #1 (minor; supersedes F02-2's residual). Every other location (operation, root field, spread, inline, fragment definition) is refused; the browser run served all 13 stock mutations, so no stock document is wrongly refused.
- **Stream cuts:** correct. Per-frame `cut || !alive` before a queued frame goes out (`stream.rs:485`), expiry via `response_until`, `close_session` at sign-out (`main.rs:150`), `session_is_live` false on a store read error (`identity.rs:458-460`). `touch_session` updates only `last_active_at`, not `expires_at` (`standalone/auth.rs:807`), so the fixed deadline is the real expiry — no live session cut early. Guard drop compares the serial (`stream.rs:336-346`).

## Q3 — `CommitFault` in production
Acceptable as it stands (finding #2, note). It is `#[doc(hidden)]`, one-shot, `None` by default, and only tests call `inject_commit_fault` (grep: `tests/state.rs`, `tests/view_writes.rs`); no env, config or HTTP path reaches it. Integration tests need it exported, so `#[cfg(test)]` would not work; a cargo feature is cleaner hygiene but not required for acceptance.

## Q4 — "recorded but not built"
Not a reason to hold. The supported mode is one process on an embedded store whose exclusivity was checked by a run; an import cannot overlap a write today, and a process dying between commit and publication loses only the live announcement — reads stay correct (the mark reloads). Both are recorded requirements of a future shared-store mode (`state.md:21`, `notes:887`).

## Follow-ups (not blockers)
1. Finding #1: refuse a directive on a variable definition.
2. State replay is 88/93, the five differing only in `FindMinimalMetadata` hash tokens the reference moved after the base import (`notes:869`); a fresh state import restores 93. Not an engine difference.
3. Doc 14 rule 17 / part F observation should be carried into `14-view-writes-observed.md` (done per `notes:893`).

## Not read
Full `apply.rs` clauses, `view-rules-lib.mjs` lexer, most of `viewimport.rs` and `crm-import`, the identity gate beyond liveness, `startup.rs` beyond the stream open, the twin/browser tools and recordings beyond `F.summary.json`.

## Requested checks
- **RC1** (finding #1): cwd `eck/`; workspace-write. On the demo gateway (no upstream), sign in as the demo user and POST `/metadata` `{"query":"mutation ($id: String! @skip(if: true), $input: UpdateViewInput!) { updateView(id: $id, input: $input) { id } }","variables":{"id":"<view>","input":{"name":"probe"}}}`. Settles it: today it is served and committed (defect); after the fix it is refused by name with no store write. Budget 5 min.
- **RC2** (state-replay drift): cwd `eck/`; workspace-write + reference. Fresh `crm-import --state-only` from the reference, then `native-state-replay.mjs`. Observe 93/0/0/0, confirming the 88/93 was token drift. Budget ~2,000 requests / 30 min.
- **RC3** (F02-5/F03-3, group M): cwd repo root; workspace-write. With the demo gateway running, run `eck-crm key list` against its store directory. Observe os error 33 (a second process cannot open it), confirming the overlap is unreachable today. Budget 2 min.

---

### Findings

- **F09-1** [minor] `eck/crates/crm-gateway/src/state/write.rs:516`, `eck/crates/crm-gateway/src/state/write.rs:521` - observed_document checks a variable definition's name, rendered type and default but not its directives, so a view mutation document carrying a directive on a variable definition (e.g. $id: String! @skip(if: true)) passes the recorded-shape check and is served and committed, although the reference rejects such a document at validation. This violates invariant 2 (only the recorded document shape is served; any other shape refused by name). It is the residual of F02-2: the missing-binding commit is fixed, this directive location was not covered. Trigger: POST /metadata of a recorded-shape view mutation with a directive on one of its variable definitions, from a caller with VIEWS. Evidence: read-code: declared is (name, render_type) pairs; the only extra check is default_value.is_some(); directives on variable definitions are never inspected; read-code: directives are checked on the operation and the root field, and arguments must bind to their own variable, but nothing checks VariableDefinition.directives; the rule then receives the bound arguments and writes; read-code: collect_fields refuses directives on fields, spreads, inline fragments and fragment definitions at projection, so those locations are covered; a variable-definition directive is upstream of the selection and never reaches collect_fields; inferred: a directive not valid on a variable definition (e.g. @skip) or an unknown directive is a validation error the reference returns before execution; the engine instead serves the write. Verify: RC1: send the document with @skip on $id to the demo gateway and observe it is served and the row renamed (defect); after the fix it must be refused by name with zero store writes. Remedy: In observed_document, refuse any variable definition with a non-empty directives list (and any directive the recordings never show), by name, before the rule runs; add a case to only_the_observed_document_is_served. Supersedes: F02-2.
- **F09-2** [note] `eck/crates/crm-store/src/standalone.rs:72`, `eck/crates/crm-store/src/standalone.rs:310` - CommitFault and the pub inject_commit_fault setter are compiled into the production store binary (not behind a cargo feature). As it stands this is acceptable: the field defaults to None, the seam is one-shot and #[doc(hidden)], and only integration tests call it - no env, config or HTTP path can set it. It is a hygiene risk, not a reachable defect. Trigger: A future code path that exposes inject_commit_fault to configuration or a request would let a caller force a commit outcome; none exists today. Evidence: read-code: commit_fault: StdMutex<Option<CommitFault>> defaults to None; commit_state matches the fault only when Some; inject_commit_fault is pub #[doc(hidden)]; ran-command: the only callers are crm-store/tests/state.rs and crm-gateway/tests/view_writes.rs; lib.rs re-exports the type; no src caller outside the store itself. Verify: Confirm no src path outside tests calls inject_commit_fault (grep) and that the gateway exposes no route or env reaching it; optionally move the seam behind a cargo feature used by the test targets. Remedy: Keep it unreachable from any request/config; for hygiene gate CommitFault and inject_commit_fault behind a cargo feature enabled only for test builds, since integration tests cannot use #[cfg(test)].

### Prior findings

- F02-1 - fixed - Part A: forward_marked refuses before any write with no upstream; resolved_roots finds view mutations through fragments; batch refused whole. routing.rs:352-467 assert 0 forwards/0 marks both modes.
- F02-2 - still-open - Primary trigger fixed (observed_document binds arguments, refuses unbound/extra/wrong-type). Residual: directives on variable definitions unchecked - superseded by finding #1 (narrowed claim).
- F02-3 - fixed - Part C: change id in the mark, reconcile after any commit error, typed conflict for statements and message-only for the commit; state.rs:634 test.
- F02-4 - fixed - Part E: caller computed inside the lock on every attempt (write.rs:185-191); the_caller_is_computed_again_for_every_attempt (view_writes.rs:1100).
- F02-5 - still-open - Not built, by decision (group M): embedded-store exclusivity (os error 33 run) makes an import overlap unreachable today; recorded requirement of shared-store mode. Not a hold reason (Q4).
- F02-6 - fixed - Part F: observed on the reference (reader/F.summary.json) that a restricted subscriber receives the same view events as Admin; engine already matches; doc 14 rule 17.
- F02-7 - fixed - Part G: per-frame cut+alive check (stream.rs:485), close_session at sign-out, response_until expiry, session_is_live false on store error (identity.rs:458).
- F02-8 - fixed - Part H: registration serial; guard drop removes only its own (stream.rs:336-346); test the_guard_of_an_evicted_stream…
- F02-9 - fixed - Part I: guard_write refuses other-workspace (apply.rs:165-173); importer stops on mixed workspaces (viewimport.rs:325); clauses.rs:1373.
- F02-10 - fixed - Part J: proofProblems written, printed and part of the exit (view-live-twin.mjs:470-744); final read failure, missing baseline, unlistable cleanup, unexpected diff each non-zero.
- F02-11 - fixed - Part K: control_from_text refuses a duplicate collection (state.rs:452); viewimport refuses duplicate collectionHashes (viewimport.rs:72).
- F02-12 - fixed - Part K: read_state refuses a format-2 state with no control (state.rs:368) and counts differing from the mark (state.rs:385-396); a_damaged_state_stops_the_start_by_name.
- F03-1 - fixed - Same as F02-1 (part A): root-fragment view mutation goes native and is refused, never forwarded, no stale mark.
- F03-2 - fixed - Same as F04-2 (part C): reconcile from the mark; Unknown drops state and closes streams.
- F03-3 - still-open - Same as F02-5: deferred by decision M; unreachable in the single-process embedded mode; shared-store requirement recorded.
- F03-4 - fixed - Same as F02-6 (part F): restricted-subscriber visibility observed and matched.
- F03-5 - fixed - Part D: many-writers race and two-view-writes tests; part C reconcile tests cover unknown commit outcomes.
- F03-6 - fixed - Part K: REST rows without id / listed twice refused in ingest_rest (norm.rs:202,211), which crm-import/src/state.rs:258 calls; read_state count check closes the lower path.
- F04-1 - fixed - Part A: fragment/batch detection + forward_marked; routing.rs and view_writes.rs:545 tests; no stale poison, no forward.
- F04-2 - fixed - Part C: change id + reconcile + Unknown handling; state.rs:634 and view_writes.rs:803,1160.
- F04-3 - fixed - Part D: many_writers_on_one_mark_one_winner_per_revision (state.rs:732) and two_view_writes_at_once (view_writes.rs:934).
- F04-4 - fixed - Part L: no_rule_removes_a_row_and_puts_it_again_in_one_write (clauses.rs:1400) proves no recorded case emits it; latent path unreachable.
- F04-5 - fixed - Part D: a_create_view_whose_state_moved_is_made_again_once (view_writes.rs:1016) asserts the asked id lands once and is announced once.
- F05-1 - fixed - Same as F02-1/F04-1 (part A).
- F05-2 - fixed - Same as F04-2 (part C): reconcile decides from the mark, including a typed conflict reported after a durable commit.
- F05-3 - fixed - Part A: a JSON array is read element by element; one holding a view mutation is refused whole with no mark; with no upstream a batch holding none is refused before any write (state.rs:340-353).

## Verdict: ACCEPT

All five of my round-1 findings are resolved with kept failing-then-passing tests, the panel's other findings are fixed or decided (M), and stage 3 introduces only one minor crafted-shape gap (a directive on a variable definition is served though the reference rejects it) plus an explained oracle token drift — neither blocks acceptance.

### Blockers

- **F02-1** (prior, fixed) `eck/crates/crm-gateway/src/state.rs:299` - Fragment-wrapped view mutations and JSON batches can escape the native serve-or-refuse gate, mark local state stale, and reach a configured upstream.
- **F02-2** (prior, still-open) `eck/crates/crm-gateway/src/state/write.rs:188` - Native mutation execution can commit a write whose GraphQL document fails validation. Resolver inputs come from matching variable names even when the document omits their argument bindings.
- **F03-1** (prior, fixed) `eck/crates/crm-gateway/src/state.rs:319` - A view mutation wrapped in a named or inline fragment bypasses the native view-write route, marks the stored state stale, and is forwarded instead of being served or refused by the view rule.
- **F03-2** (prior, fixed) `eck/crates/crm-store/src/standalone.rs:1123` - A commit timeout or other ambiguous commit error is classified as `Fault`, causing a refusal with no memory swap and no frames even if the transaction actually committed; a crash or panic between commit and publication has the same lost-event window.
- **F04-1** (prior, fixed) `eck/crates/crm-gateway/src/state.rs:323` - A view mutation wrapped in a top-level fragment spread or inline fragment, or sent in a batched JSON array, is not detected as a view write: handle() marks the stored state stale and forwards it. With an upstream configured the reference executes the view mutation (breaking 'never forwarded - the reference is not to learn of it'); without one the client gets a named refusal but the stale mark persists, so every later native state read is wrongly refused until re-import. This breaks invariant 5 and write.rs's own rule that a refusal which changed nothing is no reason to mark the state stale.
- **F05-1** (prior, fixed) `eck/crates/crm-gateway/src/state.rs:319` - A mutation whose root selection is a fragment spread or an inline fragment containing a view mutation never enters view_write. handle collects only Selection::Field names, so the Option collect fails, collect_fields still resolves updateView, and the handler marks the workspace state stale and returns Forward. With no upstream, forward then refuses, after the stale mark is stored, and later native reads and view writes stay refused until a new import.

### Unproven scenarios

- Two gateway processes on one store: the embedded store's exclusivity was checked by one run (os error 33) but not by a kept test; shared-store mode is unbuilt.
- A process dying between commit and publication: reads stay correct by reload, but the live announcement is lost and there is no replay to open streams (recorded, not built).
- The reconcile 'Moved after a failed commit' branch (mark moved to another change between commit and re-read) is not exercised - it cannot occur while one process holds the write lock.
- State replay 93/93 on the current base: the reference's hash tokens moved after the import; a fresh import is needed to restore it (RC2).
- A directive on a variable definition (finding #1) is served though the reference rejects it - not covered by the recorded shapes or the browser run.
- The second-screen filter/sort chip behaviour against the reference in a browser (carried follow-up from 2b-4).
- Board cards (opportunitiesGroupBy refused by name - next package).

### First-run checklist (observable)

- [ ] Gateway starts on a fresh wp064-store2 copy: 'native state is on' with view_rows=756, revision=0, stale=false; a damaged format-2 store (no control, count mismatch, duplicate hash collection) is refused at start by name.
- [ ] A fragment-wrapped view mutation and a batch holding one are refused by name; the log shows 'refused: no upstream' / 'refused: a batch that holds a view mutation', the stale-mark counter stays 0, and a following FindAllViews is still served natively (x-served: native).
- [ ] Every committed write logs 'a view write committed' (revision=previous+1, events>=1) then 'the frames of a view write published' (delivered=open workspace streams, closed=0); a second session receives the matching event: next frames in commit order without reload.
- [ ] An injected AfterCommit fault logs 'the commit ... reported an error, and the change landed' and the write is answered 200 once with its frames; an AfterCommitRereadFails fault answers 'the outcome of the write is unknown', drops the in-memory state and closes the workspace's streams (clients reconnect and re-read).
- [ ] A refused write (UNLISTED, INDEX first override, other-workspace, unobserved document shape) makes no write_state_change call and sends no frame; the mark stays unchanged.
- [ ] The live twin exits 0 with proofProblems: [] and 0 views left on the reference; a simulated final-read failure or unexpected final diff exits non-zero with a PROOF MISSING line.
- [ ] Two concurrent view writes (one createView) both answer 200 with ids equal to the stored rows, two revisions, nothing doubled, frames in the store's event order.
