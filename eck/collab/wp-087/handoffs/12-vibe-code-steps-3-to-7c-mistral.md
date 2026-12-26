# Handoff 12 - Mistral Vibe (vibe): code-steps-3-to-7c-mistral

Date: 2026-12-25 21:57 local. Author: Mistral Vibe (vibe) (model deepseek-v4-1-flash-1017, effort max), vibe 3.2.7.
Reviewer: mistral :: deepseek-v4-1-flash-1017 [vibe] (provider from roster, model from roster; engine vibe (C:\users\dmytro\.local\bin\vibe.exe); provider fingerprint db3eb348e7b4; harness vibe 3.2.7).
Preflight: ok: signed in (usable reply 12 min ago).
Effort: max sent (requested max, mapping vibe-v1, by caps-v1: engine:vibe, any model; the top level of deepseek-v4-1-flash-1017 from Vibe's model catalog; not confirmed by the provider). Consultation id: 63f0d584-fbe1-492f-9197-68384265dfb2.
Invocation: `codex-consult.ps1` (mode: new, sandbox: read-only, purpose: diff-review). Argv: `vibe --prompt-file C:\Users\Dmytro\AppData\Local\Temp\codex-consult-prompt-410eea5103e440e996bac82a69ccbab8.txt --output streaming --approval-policy ask --enabled-tools read_file --model deepseek-v4-1-flash-1017 --thinking max` (prompt from a file: --prompt-file).
Isolation: the reviewer ran in a throwaway git worktree `C:\Users\Dmytro\AppData\Local\Temp\c3-kimi-wt-31b6390b8ba8442a9dcdff9675ed63fa` of HEAD 27ba4e210f58a36126f5ad00332354331f017f9b (removed after the run). The main working tree was dirty at launch; the reviewer saw the committed HEAD only.
Parent thread: (none - new thread; no thread of lineage mistral :: deepseek-v4-1-flash-1017 in this task's ledger; other lineage(s): mistral :: zai-glm-5-3-flash [vibe], zai :: GLM-5.4 [zcode], meta :: muse-wonder-1.0 [muse], gemini :: gemini-4-neon-xhigh [agy], meta :: muse-spark-1.3-contributor [muse]). Result thread: `2525df96-c558-47f4-528d-7658d25f08ea` (source: events).
Brief: `eck/collab/wp-087/handoffs/10-claude-code-steps-3-to-7c.md` (sha256 b50d8aa2a141). Reviewed: 27ba4e210f, base 27ba4e210f58a36126f5ad00332354331f017f9b, tree sha256 fd51c4c92f90, 0 changed files.
Bridge outcome: usable reply. Wall time: 660.2 s. Tokens: in 6433136 (cached 6297856), out 55268, reasoning 0.
Engine turns: 2.
Warnings: the brief names the git range `f5c194250d..233258d9f3`, but the vibe reviewer has no shell to run git: pass -Diff f5c194250d..233258d9f3 so the change reaches it as a patch file.
Timeout: 3600 s (the default of purpose diff-review); continuation after a timeout kill: up to 900 s.
Verdict: HOLD - The records and REST entries now take one `Current` and check the mark again, but the `/metadata` read entry does neither — it can answer 200 from a state the store has just marked stale — and a view write or an ambiguous record commit is answered with a code that invites the client to repeat a write that may have landed. Findings: 0 blocker, 3 major, 2 minor, 0 note (F12-1..F12-5, tracked in `findings.json`). Structured reply (prompt-only transport): `handoffs/12-vibe-code-steps-3-to-7c-mistral.reply.json`.
Format repair: succeeded in 105.7 s - the first reply was prose (not valid JSON: expected `,` or `}` at line 5 column 4720); one repair turn resumed thread `2525df96-c558-47f4-528d-7658d25f08ea` and converted it. Drift: 2 note(s): requested checks differ: prose none, reply_markdown RC1, RC2; 39 of the 40 prose sentences (>= 60 chars) are not in reply_markdown (first: '`crm-store/tests/model.rs` injects `commitfault` into `chang...'). The original prose follows the structured section and is kept as `handoffs/12-vibe-code-steps-3-to-7c-mistral.original.md`.
Raw event stream: `handoffs/12-vibe-code-steps-3-to-7c-mistral.events.jsonl`; further turns: `handoffs/12-vibe-code-steps-3-to-7c-mistral.repair.events.jsonl`.
Verbatim reply follows.

---

# Review of WP-087 steps 3-7c, HEAD 27ba4e210f

No shell in this consultation, so I could not run `git diff f5c194250d..233258d9f3`: I read the merged files at HEAD and quote their lines (line `null` where I could not pin one).

## 1. An interleaving that breaks an invariant

**`/metadata` reads answer without the last read of the mark (finding #1).** `decide` takes `current()` once (state.rs:762), makes the answer, and the only look afterwards is `newer_than` (state.rs:423-437), which compares the *in-memory* `Loaded` with the `Current` it was made from; it reads the store mark only when this process has itself swapped or dropped its copy. The records path does the opposite: `settled`/`is_still` re-reads the mark after the answer, an error answer included (settled.rs:47, :98).

Sequence: (1) request A reads `/metadata` `{ objects(paging:{first:1}) { ... } }`, `current()` gives revision R, `stale=None`; (2) request B, a forwarded `/metadata` mutation, calls `StateServing::stale` -> `mark_state_stale`; (3) A finishes `read()` and asks `newer_than` — `loaded` is still R, so `Ok(None)`, `break outcome`, and A answers 200 `x-eck-served: native` from a state the store has just marked stale. `Current::fresh()` is checked at the top of the loop only (state.rs:784), never after the read. Same root, second shape: `Loaded::as_marked` accepts `self.revision >= mark.revision` and takes `stale` from the *older* mark, so a `Current` can pair a state of revision R+1 with the stale flag of revision R.

The other interleavings the brief names hold up. The unknown outcome clears `loaded` while the commit task still owns `writing` (write.rs:432-441), so no stale `swap` can follow it (`swap` only writes into an existing `Loaded` whose revision is `made_from`). A model change always bumps the state revision inside the transaction (`step_in` compares generation, revision, model_revision and stale), so the `swap` guard and `as_marked` both catch it. The held-back read makes its last answer under `writing` (state.rs:801-817). `/rest` and `GetCurrentUser` hand one `Current` down (`run`, `member`, `ask_of`).

## 2. A path that takes the model or the rights from a second moment

None among readers of permissions: `computed_of`/`computed_by`, `texts_of`, `ask_of`, `searched`, `Menu::shown` and `snapshot_of` (state.rs:853 binds the snapshot's `ask` to the state just loaded) all take the taken `Current`; `RoleInputs::read` runs per snapshot. The remaining second moment is the mark itself, #1.

## 3. Where absent and null still differ

Ordering is fixed (`IF p = NONE THEN NULL`). Two places remain: (a) `rows_from` (crm-exec/src/write.rs) deletes unknown *null* keys from `row.before` before it becomes the event's `before`, so the log says absent where the disk holds null while the previous event's `after` held the null — replay and mesh hash keep the null (still F08-4); (b) order.rs:395 normalises only when `term.leaf.nullable && !term.is_id()`, so a leaf the metadata calls non-nullable keeps `NONE` and `NULL` apart (unproven; I did not read how a composite part's `nullable` is built).

## 4. Locks and memos

No inversion: every path takes `writing` before `loaded`, and `current()` takes only `loaded`. But `current()` holds `loaded.write()` across `read_workspace` and a snapshot build, so every concurrent reader (which needs `loaded.read()`) waits for a whole reload. The memos (`computed`, `search`, `texts`) are keyed on the snapshot or on (generation, model_revision), and a role or locale change raises `model_revision` (`raises_model`) — they do not outlive their model.

## 5. A test that would pass with its fault

`model_moves.rs` passes with #1: it never sends a `/metadata` read — the one entry without `settled` — only `/graphql` and `/rest`. No test drives a view write while the model moves, so #2 is unheld. `crm-store/tests/model.rs` injects `CommitFault` into `change_model` only; `apply`'s ambiguous commit (#3) is untested.

## Not read

`crm-exec::execute_write`/`ExecError` construction, `crm-import`, `crm-migrate`, `effects.rs`, `crm-state/{edit,copies}.rs`, `state/model.rs`, `stream.rs`, `identities.rs`, `rest/metadata.rs`, `crm-store/tests/{state,store,edit_probe,mark}.rs`, and the design document.

## Requested checks

RC1: in `eck/crates/crm-gateway/tests/model_moves.rs`, hook `ReadStage::Looked` once to `mark_state_stale(AT, "a mutation")` and send `rig.post("/metadata", "{ objects(paging:{first:1}) { edges { node { id } } } }")`; run `cargo test -p crm-gateway --features test-hooks --test model_moves`. workspace-write, one file, ~5 min. Observation: a `Refused`/`Forward` naming "stale" would refute finding #1; today it is `Answer` with `x-eck-served: native`.

RC2: extend `a_model_that_changes_every_time_is_refused_by_name` with `rig.post("/metadata", "mutation { createView(data: {name: \"v\"}) { id } }")` under `hook(Taken, usize::MAX, turn)` and read `errors[0].extensions.code`. workspace-write, one file, ~5 min. Observation: `eck_unsupported` today (finding #2), `eck_model_moved` per invariant 2.

---

### Findings

- **F12-1** [major] `eck/crates/crm-gateway/src/state.rs:423`, `eck/crates/crm-gateway/src/state.rs:789`, `eck/crates/crm-gateway/src/state.rs:784`, `eck/crates/crm-gateway/src/state/settled.rs:98` - A `/metadata` state read answers without ever reading the store mark again after its last store read. `newer_than` (state.rs:423-437) only compares the in-memory `Loaded` with the `Current` the answer was made from and calls `current()` (the only mark reader) only when that in-memory copy moved; `Current::fresh()` is consulted at the top of the loop, before the read. The records/REST entries instead re-read the mark in `is_still` (settled.rs:98). So a `stale` mark written while a `/metadata` read runs - by the same gateway's forwarded mutation through `StateServing::stale`, by a second gateway, or by `crm-import`'s generation change - is never seen: the request answers 200 with `x-eck-served: native` from a state the store has just marked stale, contradicting state.rs's own 'Never a stale answer' and the brief's 'The outermost entry reads the mark once more ... before it answers, an error answer included'. Second shape of the same hole: `Loaded::as_marked` requires `self.revision >= mark.revision` and copies `stale` from that (older) mark, so a `Current` can pair a state of revision R+1 with `stale=None` read at revision R. Trigger: Request A (a `/metadata` objects read) calls `current()` and gets revision R, stale=None; concurrently request B forwards a `/metadata` mutation and writes the stale mark; A's `read()` finishes and `newer_than` sees an unchanged `loaded`, so A answers natively. Evidence: read-code: `newer_than` compares `loaded` with `read` (generation, revision) and returns `Ok(None)` without touching the store when they match; `current()` is the only caller of `read_state_mark`; the loop checks `fresh()` only at its top.; read-code: the records path uses `settled`, whose `is_still` re-reads the mark after `make` and whose `ModelStamp` includes `stale` - the contrast that shows the state path lacks the check.; read-code: `Loaded::as_marked` returns `Current { revision: self.revision, model_revision: self.model_revision, stale: mark.stale.clone() }`, i.e. the loaded state's revision with the mark's stale flag, on `self.revision >= mark.revision`. Verify: In `model_moves.rs`, hook `ReadStage::Looked` once to `store.mark_state_stale(AT, "a mutation")` and send a `/metadata` read, then read the HTTP answer. Remedy: Give the state-read branch the `settled` treatment: re-read the mark (`read_state_mark`) after the last store read, before the answer, and re-make the answer when generation, revision or `stale` differ - or wrap `decide`'s Query branch in a check equivalent to `is_still` keyed on (generation, revision, model_revision, stale). Also compare `Loaded::model_revision` with `mark.model_revision` in `as_marked` and take `stale` only from a mark not older than the loaded state. Supersedes: F04-10.
- **F12-2** [major] `eck/crates/crm-gateway/src/state/write.rs:439`, `eck/crates/crm-gateway/src/state/write.rs:449`, `eck/crates/crm-gateway/src/state/settled.rs:38` - A view write that ran out of attempts or whose commit outcome is unknown is answered `by_name(...)`, i.e. `StateVerdict::Refused(refusal(..))` with `extensions.code: eck_unsupported` (HTTP 200 on `/metadata`), where invariant 2 names `eck_model_moved` for 'nothing was written' and `eck_written_answer_unread` for 'it may have landed, do not repeat'. `Unsettled::Moved` and `Unsettled::AnswerUnread` (settled.rs:38-56) hold the right words but are only reachable from the records path; a client that reads `eck_unsupported` ('not served natively') will reasonably retry the mutation, which for an unknown outcome can duplicate a view. Trigger: A `/metadata` view mutation (`createView`, `updateView`, a navigation-menu write) whose model changes on every attempt, or whose `write_state_change` returns `StateWriteError::Unknown`. Evidence: read-code: `Err(StateWriteError::Unknown(why)) => { warn!(...); return by_name(format!("{name}: the outcome of the write is unknown ...")) }` and, after the loop, `by_name(format!("{name}: the stored state moved {MAX_ATTEMPTS} times ... it is refused, not guessed"))`.; read-code: `Unsettled::Moved.told()` is `eck_model_moved` and `Unsettled::AnswerUnread.told()` is `eck_written_answer_unread`, used only via `Native::failed`.; read-code: `by_name` always builds `StateVerdict::Refused(refusal(why))`. Verify: Send a `/metadata` view mutation under `hook(ReadStage::Taken, usize::MAX, turn)` and read `errors[0].extensions.code`. Remedy: Answer view writes from the same `Unsettled` vocabulary: `Moved` for attempt exhaustion, `AnswerUnread` for `StateWriteError::Unknown`, keeping `by_name` only for genuine non-support. Supersedes: F09-4.
- **F12-3** [major] `eck/crates/crm-store/src/standalone.rs:755`, `eck/crates/crm-gateway/src/native.rs`, `eck/crates/crm-gateway/src/state/settled.rs:81` - An ambiguous commit of a record batch is neither reconciled nor reported as unwritten-safe. `StandaloneStore::apply` ends with `tx.commit().await.map_err(db_error)?` - unlike `write_step`, which goes through `reconcile` and asks the mark for the change id - so a commit whose outcome is unknown comes back as `StoreError::Unavailable`/`Timeout`. The gateway maps exactly those two to `Wrote::Unclear` (native.rs, `handle_mutation`'s error match), and `settled` short-circuits `(_, Wrote::Unclear) => return Ok(answer)` (settled.rs:81) - so no model check is made and the client receives `eck_store_error`, not `eck_written_answer_unread`. The same `Unclear` arm is why `menu_follows` is never called for such a write (`soft_deleted` lives in `ExecError::AnswerUnread` only), so the navigation menu items of a record deleted by a request whose commit was unclear are never removed. Trigger: `apply` commits a `deleteThing`/`createThing` but `tx.commit()` reports a conflict/timeout (a real store, or `CommitFault`); the record may be written while the answer says the store failed. Evidence: read-code: `tx.commit().await.map_err(db_error)?;` then `self.remember(unknown); Ok(Applied{..})` - no mark re-read, in contrast with `write_step` + `reconcile` in standalone/state_write.rs:265-330.; read-code: `ExecError::Store(StoreError::Unavailable(_) | StoreError::Timeout) => Wrote::Unclear`, all other errors `Wrote::Nothing`; `Wrote::Unclear` never calls `menu_follows`.; read-code: `(Ok(true), _) | (_, Wrote::Unclear) => return Ok(answer)` - an unclear write is answered without the mark check. Verify: Inject `CommitFault::AfterCommitRereadFails` (or `ConflictAfterCommit`) into `apply` for a single `deleteThing` and read the answer's code and the record's state. Remedy: Reconcile `apply`'s commit the way `write_step` does (re-read the mark/row revisions and report `Applied` when the batch landed), and map an unreconciled outcome to `ExecError::AnswerUnread` so the gateway answers `eck_written_answer_unread` and still removes the menu items. Supersedes: F07-6.
- **F12-4** [minor] `eck/crates/crm-gateway/src/state/deleted_records.rs:61`, `eck/crates/crm-gateway/src/state/deleted_records.rs:95` - `remove_items_of` gives up after `MAX_ATTEMPTS` and reports it only as a warning in a detached task: the delete has already been answered 200 to the client, and the menu items of the deleted record stay for good (nothing re-scans them later). The reference does this in a job with no such bound, so 'the items go with the record' - which the module promises - is only usually true under contention. Trigger: Four consecutive `Moved` outcomes while removing menu items (a gateway issuing view writes or change_model in a loop) after a successful `deleteThing`. Evidence: read-code: `records_deleted` spawns `remove_items_of`, whose loop over `0..MAX_ATTEMPTS` ends with `Err("the stored state moved each time")`, and the caller only `warn!("the navigation menu items of deleted records stay")`. Verify: Raise the view-write rate (a hook turning the model every time) during a `deleteThing` of a menu-pinned record and re-read `navigationMenuItems` after the delete. Remedy: Queue the outstanding (workspace, record-ids) removals and retry them on the next state read or write instead of dropping them, or let the delete's answer carry the removal when it cannot be made.
- **F12-5** [minor] `eck/crates/crm-gateway/tests/model_moves.rs:439`, `eck/crates/crm-store/tests/model.rs:340` - The tests do not cover the two paths that carry the open defects: `model_moves.rs` exercises only `/graphql` and `/rest/things`, never a `/metadata` state read (the one entry that has no `settled`) and never a view write, so findings #1 and #2 pass unnoticed; `crm-store/tests/model.rs` injects `CommitFault` only into `change_model`, so `apply`'s unreconciled commit (#3) and its `Wrote::Unclear` consequence are untested. The record-write tests do prove their named faults otherwise: `taken == 1` + one record for 'never made again', `taken == 2` + 3 events for 'made again and written once'. Trigger: Reintroduce either defect and run the suites: they stay green. Evidence: read-code: `rig.ask` posts `/graphql`, `rig.rest` gets `/rest/things`, `post("/metadata", ...)` appears only in the helper's signature (endpoint parameter) - every test uses one of the first two.; read-code: `inject_commit_fault` is used five times, all around `store.change_model`; `records_are_written_only_from_the_model_they_were_made_from` calls `apply` with no injected fault. Verify: Run `cargo test -p crm-gateway --features test-hooks --test model_moves` and `cargo test -p crm-store --test model` and list the requests each test sends. Remedy: Add a `/metadata` read case under `ReadStage::Looked` with `mark_state_stale`, a view-write case under `Taken` with a moving model, and an `apply` case with `CommitFault::ConflictAfterCommit`.

### Prior findings

- F03-1 - fixed - `run_view_write` takes `writing`, then `current()`, then `callers.view_caller(&current)`, and a `Moved` retry recomputes both from a fresh `Current` (write.rs:296-410).
- F03-2 - fixed - A view write UPSERTs only `crm_state_control:current` from its own rows; the made/removed/withheld lists live in the separate model row that a view write never touches (state_write.rs:445-470). The read side is F07-5.
- F03-3 - fixed - `raises_model` is keyed per entity type and per root field, and a type or root on neither list is refused by name (model.rs:171-198).
- F03-4 - not-checked - crm-import not read.
- F03-5 - not-checked - record-event payload sizes not measured; the state journal writes one event per changed row.
- F03-6 - not-checked - `ModelRow.withheld` exists; no reader of it found in the snapshot path (F07-5).
- F03-7 - fixed - `StateMark::from_data` reads a mark of version 1 and defaults `model_revision` to 0 when absent (state.rs:286-292).
- F03-8 - not-checked - rule semantics (Fill/MapValues/Move) are step 7d.
- F03-9 - not-checked - step-5 doc test not read.
- F03-10 - not-checked - crm-migrate and the fill path not read.
- F04-1 - fixed - order.rs emits `(IF p = NONE THEN NULL ELSE p END) AS crm_v<i>` and the null test `(p = NONE OR p = NULL)`; the text-key path maps `None | Some(Null)` to `None`.
- F04-2 - fixed - `unmoved` compares generation, model_revision and stale inside the transaction; `computed_by` refuses a stale state before any record write; `crm-store/tests/model.rs` asserts it.
- F04-3 - still-open - an empty batch still returns before the mark is read, and a read is one `settled` attempt whose store reads are not atomic - `is_still` compares only the model, so a multi-read query can still span two revisions of records; the AnswerUnread half is now the `ctx.written` mechanism.
- F04-4 - fixed - `Startup::current_user` runs under `settled` and `current_user_of`/`member`/`ask_of` take the one `Current`; `Callers::view_caller(&Current)`.
- F04-5 - not-checked - three-phase fill/drop is step 7d.
- F04-6 - not-checked - rule vocabulary not exercised.
- F04-7 - still-open - `swap` can no longer re-populate a cleared `loaded`, but `Loaded`/`Current` still hold no model row: `snapshot_of` is given only `stored.import`, so nothing in the serving path reads made/removed/withheld.
- F04-8 - not-checked - record-event amplification not measured.
- F04-9 - not-checked - merge order and flags not re-checked.
- F04-10 - fixed - the reload reuses `l.snapshot` when generation and model_revision match, so a race with a view write costs a state re-read, not a snapshot rebuild; the state re-read remains and is latency only.
- F05-1 - still-open - publish recheck of NoDuplicates/NoNulls with no abort path is step 7d.
- F05-2 - fixed - `ExecError::ModelMoved` is mapped in `Native::failed` and `settled` re-makes the request when `Wrote::Nothing`; `records_are_written_only_from_the_model_they_were_made_from` and `model_moves.rs` cover it.
- F05-3 - fixed - `snapshot_of`'s `ask` is closed over the state just loaded (state.rs:853-860), and `RoleInputs::read` runs inside that closure.
- F05-4 - fixed - `model_revision` defaults to 0 for a mark written before it existed.
- F05-5 - not-checked - crm_event consumers not enumerated.
- F05-6 - still-open - no query-site audit for NULL-without-NONE; the mesh normaliser not read.
- F05-7 - not-checked - crash table; announce outcome is `ModelError::Unknown` in the store, the caller side is 7d.
- F05-8 - not-checked - type/composite/relation-target rule gaps not re-checked.
- F05-9 - not-checked - rollout notes not checked.
- F05-10 - fixed - a model move during a read is caught by `settled`'s mark check for /graphql and /rest and the request is re-made; the /metadata side is finding #1.
- F07-1 - not-checked - MorphTail/Field-stub plan checks are 7d.
- F07-2 - not-checked - Plan/StateEdit contract not read (state/model.rs not read).
- F07-3 - not-checked - checks 1-5 not read.
- F07-4 - still-open - `canonicalize` rejects an unknown key and `rows_from` strips unknown nulls from `row.before` before it, which settles item (3); items (1) log divergence, (2) `{}` vs null and (4) the query-site audit remain.
- F07-5 - still-open - `struct Loaded` still carries only generation, revision, model_revision, state, snapshot - no crm_state_control:model and no import mark - and nothing in the serving path reads the model row.
- F07-6 - still-open - `Executed.committed` and `ctx.written` now distinguish written from not; the `Unclear` path still skips `menu_follows` and still answers a plain store error (finding #3), and a 0-row bulk write is retried only via `settled`'s model check.
- F07-7 - not-checked - check_unique and the rule edges not read.
- F07-8 - not-checked - size counting is in the design/7d.
- F07-9 - not-checked - `known_tables` refresh after `reconcile` not read.
- F08-1 - fixed - `ModelChange`, `ModelExpected`, `StateRows`, `ModelRow`, `ModelChanged`, `ModelError` are defined in crm-store/src/model.rs.
- F08-2 - not-checked - copy checks not read.
- F08-3 - not-checked - no check ties RecordEdit/tables/control to the definition diff; not read.
- F08-4 - still-open - `rows_from` records absent where the row holds null, so a replay or a mesh hash keeps the null (see Q3).
- F08-5 - still-open - the store reconciles an unknown commit through `mark.change`, but the caller's answer for `ModelError::Unknown` is still step 7d.
- F08-6 - not-checked - model row lifecycle not traced.
- F08-7 - not-checked - size limit accounting not checked.
- F08-8 - not-checked - answer projection not checked.
- F08-9 - not-checked - replay contract not checked.
- F08-10 - not-checked - NoNulls on composites not read.
- F09-1 - not-checked - who judges a model mutation's permission is 7d.
- F09-2 - not-checked - the four uncaught planner mistakes not tested here.
- F09-3 - not-checked - Move onto a non-empty key and composite emptiness are rule semantics.
- F09-4 - still-open - the view-write path still answers `eck_unsupported` for `Moved`/`Unknown` (finding #2); the model-change verdicts are 7d.
- F09-5 - not-checked - check 4 and a failing effects reader not read.
- F09-6 - fixed - `step_in` names the stale state as a `Fault(Unavailable)` and `crm-store/tests/model.rs` asserts a stale state is a Fault, not a move.
- F09-7 - not-checked - the model row's ids are not validated against the definitions; not read.

## Verdict: HOLD

The records and REST entries now take one `Current` and check the mark again, but the `/metadata` read entry does neither — it can answer 200 from a state the store has just marked stale — and a view write or an ambiguous record commit is answered with a code that invites the client to repeat a write that may have landed.

### Blockers

- **F04-1** (prior, fixed) `eck/docs/wp/WP-087-definitions-from-state.md:160` - WP-087 §3.3 and Q2 claim an absent key is ordered as null (`order.rs:394`) and propose verifying Q2 by stripping all null keys from a store copy. In SurrealDB 4.0.0, `NONE` sorts strictly before `NULL` (`docs/notes/surrealdb-4-observed.md:45-48`). In `crm-core/src/order.rs:377-397`, `natural` directions (`AscNullsFirst`, `DescNullsLast`) emit `ORDER BY {value} {dir}, data.id ASC`, and `!natural` directions (`AscNullsLast`, `DescNullsFirst`, line 394) emit `ORDER BY crm_o0 {dir}, {value} {dir}, data.id ASC`. Whenever old records with an absent key (`NONE`, including soft-deleted/restored rows because `write.rs:1168-1190` skips `canonicalize`) coexist with new or updated records holding explicit `null` (`NULL` via `document.rs:133-143`), SurrealDB partitions all `NONE` rows from all `NULL` rows before applying the `data.id ASC` tie-breaker. Stripping all nulls from every row removes every `NULL`, so mixed `NONE`+`NULL` never occurs and the proposed oracle check misses the bug. Q2 also leaves `docs/ARCHITECTURE.md:401-404` (WMS mesh hashing missing vs null differently) unresolved.
- **F04-2** (prior, fixed) `eck/docs/wp/WP-087-definitions-from-state.md:136` - WP-087 §2.3 guards `Store::apply` only by checking `WriteBatch.model = Option<(generation, model_revision)>` against the state mark, ignoring `StateMark.stale`. Because `StandaloneStore::mark_state_stale` (`standalone.rs:1309-1317`) sets `crm_state_mark:current.data.stale` without changing `generation` or `model_revision`, an authenticated record write already in flight commits against a stale model, violating §2.2's promise to refuse authenticated record requests when the state is stale (unlike `write_state_change`, which rejects `mark.stale.is_some()` inside its transaction at `standalone.rs:571-576`).
- **F04-5** (prior, not-checked) `eck/docs/wp/WP-087-definitions-from-state.md:186` - Three-phase `change_model` (§§3.5–3.6) has three state-machine/crash defects: (1) §3.5 step 3 re-checks conditions (`NoDuplicates`, `NoNulls`) at `publish`, contradicting §3.6's "Always forward: the change was accepted when `announce` committed" run synchronously before `TcpListener::bind` (`main.rs:177`); a condition broken during `fill` leaves no rollback path and crash-loops startup on restart. (2) §3.5 writes shadow keys "into keys the old model does not know" during `fill` while serving the old model; any concurrent `Update` copies `row.before` (`write.rs:1832`) and calls `canonicalize(old_object, &doc)` inside `finish()` (`write.rs:1907`, `document.rs:113-116`), rejecting the shadow key as `ShapeError::UnknownKey` (and similarly during `drop` unless dropped keys are stripped before `canonicalize`). (3) `Kind::SoftDelete` and `Kind::Restore` (`write.rs:1168-1190`) bypass `finish()` completely, so they neither maintain shadow keys during `fill` nor drop old keys during `drop`. Also unspecified: who resumes `pending` if `announce` commits and returns `StateWriteError::Unknown` in a live process.
- **F05-1** (prior, still-open) `eck/docs/wp/WP-087-definitions-from-state.md:233` - The three-phase form can strand an accepted change: announce commits (change accepted, always forward), but publish rechecks NoDuplicates/NoNulls with no abort path, so concurrent writes during fill can make publish fail forever.
- **F07-1** (prior, not-checked) `eck/docs/wp/WP-087-definitions-from-state.md` - MorphTail vs Field stub contradiction breaks Check 2, Check 3, and ObjectMetadataItems. Field.morphRelations[*].sourceFieldMetadata holds {"$ref": "Field", "id": "<tail-id>"} (definitions.rs:245+, documents.json:55), so Normaliser creates 82 two-key stub Field entities ({id, name}) alongside MorphTail entities (norm.rs:483-504). Yet §1.3 states tails are "Not merged into Field" and §3.2 ("What the caller owes") lists only morphRelations and MorphTail, omitting the Field stub. If WP-076 follows §3.2 and writes only MorphTail on createOneObject/addMorphTarget, Check 3 rejects the $ref as dangling and Reader::project_object (reader.rs:377) fails every ObjectMetadataItems read with Field:<tail-id> not stored; on object rename/delete, omitting the stub leaves stale sourceFieldMetadata.name or leaked stubs. Conversely, because the 82 existing Field stubs hold only {id, name}, Check 2 ("a put entity has every key that all stored entities of its type have") collapses to {id, name} for Field and fails to catch missing keys on real Field entities.
- **F07-2** (prior, not-checked) `eck/docs/wp/WP-087-definitions-from-state.md` - §3.2's Plan, StateEdit, and Store::change_model contract has five blocking gaps preventing independent WP-087 and WP-076 implementation: (1) StateEdit.moved states "the tokens are made here" (by change_model), yet plan() returns Plan.frames: Vec<Vec<Event>> where crm_views::Event already carries updated_collection_hash (which R52 requires to match the final collection hash) and an 8-variant crm_views::Kind exhaustively matched in frames_in (state/write.rs:633); asking WP-076 to extend crm_views::Event breaks Step 7a and leaves token stamping, canonical collection order for moved, fieldMetadataOption hash mapping, and non-English frames_in undefined; (2) Plan.answer leaves GraphQL selection validation, speak(), and projection to the caller AFTER change_model commits, violating view_write's pre-commit refusal invariant (state/write.rs:341-354); (3) State::edited omits ViewState rules for put_rows/remove_rows (field_group_order, views.named, Held.absent, check_links) and "Other languages" covers only put entities while omitting put_rows (View, MinimalView, NavigationMenuItem in workspace-state.json:translated), partial ShownText::In maps, removed-entity locale cleanup, and standard-label override reversion (R42); (4) Store::change_model's structs (ModelChange, ModelChanged, ModelError), Callers::actor (needed for crm_event.actor in §3.7), model_revision in read_state_locale[s] (crm-store/src/state.rs:285,362), and Plan.tables vs put_entities(Object) parity are omitted; (5) ModelRefusal::Duplicates omits the conflicting key/value needed for R39's technical error message.
- **F07-3** (prior, not-checked) `eck/docs/wp/WP-087-definitions-from-state.md` - Checks 1 to 5 in §3.2 fail to catch forgotten additions or updates of secondary definition copies and fail to catch dangling bare-UUID links on deletion. Check 3 walks only {"$ref": ...} pointers and Check 4 builds WorkspaceSnapshot from objects(paging: {first: 1000}), Object.fieldsList, MorphTail, findManyApplications, currentWorkspace, getRoles, getPermissionFlags, and timelineActivityTypes. Consequently, Checks 1–5 silently accept: missing or stale MinimalObjectMetadata / minimalMetadata.objectMetadataItems; missing entries in fields(...) / Object.fields(...) / plain objects() / Application.content; orphan PageLayout, PageLayoutTab, PageLayoutWidget, CommandMenuItem, Index, IndexField, SearchField, or Role entities omitted from list, per-parent, or per-id roots (getPageLayouts, getPageLayoutTabs, getPageLayoutWidgets, getPageLayout(id), getRole(id), commandMenuItem(id), Object.indexMetadataList, Index.indexFieldMetadataList, Object.searchFieldMetadataList); stale Field stubs; and dangling bare-UUID deletions in View, ViewField, ViewFilter, ViewSort, NavigationMenuItem (whose dangling targetObjectMetadataId breaks every navigationMenuItems read at identifiers.rs:41), FieldPermission, Role.objectPermissions, and unlinked view rows (State::check_links is not listed in Checks 1–5).
- **F08-1** (prior, fixed) `eck/docs/wp/WP-087-definitions-from-state.md:237` - Store::change_model(ModelChange) is named but ModelChange is never defined, so the gateway and store sides cannot be implemented independently.
- **F08-2** (prior, not-checked) `eck/docs/wp/WP-087-definitions-from-state.md:219` - Checks 1-5 do not catch a forgotten or stale copy of a definition, nor an unreachable definition entity.
- **F08-3** (prior, not-checked) `eck/docs/wp/WP-087-definitions-from-state.md:221` - Nothing validates that RecordEdit, tables and the 3.5 control row correspond to the StateEdit definition diff.
- **F08-5** (prior, still-open) `eck/docs/wp/WP-087-definitions-from-state.md:185` - A live change_model whose commit outcome is Unknown has no defined resolution or safe caller response, and multi-gateway contention is not specified.

### Unproven scenarios

- Whether a non-nullable composite part's ordering leaf sets `leaf.nullable`, which decides whether `NONE` and `NULL` still sort apart there.
- Whether anything in the serving path reads the model row (`crm_state_control:model`); `snapshot_of` was passed only the import mark, but I did not read `read_workspace`.
- Whether `crm-exec::execute_write` converts a post-commit `load_around` failure into `ExecError::AnswerUnread`; `ctx.written` exists and is set after `apply`, but the conversion site was not read.
- The exact line numbers for the `Wrote::Unclear` arm in `native.rs` and for `rows_from` in `crm-exec/src/write.rs`.
- The size of the interleaving windows in finding #1 under the real store (a reload is seconds, a read is milliseconds).

### First-run checklist (observable)

_(none)_

---

## Original reply (prose, before format repair)

{
  "schema_version": "1",
  "verdict": "HOLD",
  "verdict_reason": "The records and REST entries now take one `Current` and check the mark again, but the `/metadata` read entry does neither — it can answer 200 from a state the store has just marked stale — and a view write or an ambiguous record commit is answered with a code that invites the client to repeat a write that may have landed.",
  "reply_markdown": "# Review of WP-087 steps 3-7c, HEAD 27ba4e210f\n\nNo shell in this consultation, so I could not run `git diff f5c194250d..233258d9f3`: I read the merged files at HEAD and quote their lines (line `null` where I could not pin one).\n\n## 1. An interleaving that breaks an invariant\n\n**`/metadata` reads answer without the last read of the mark (finding #1).** `decide` takes `current()` once (state.rs:762), makes the answer, and the only look afterwards is `newer_than` (state.rs:423-437), which compares the *in-memory* `Loaded` with the `Current` it was made from; it reads the store mark only when this process has itself swapped or dropped its copy. The records path does the opposite: `settled`/`is_still` re-reads the mark after the answer, an error answer included (settled.rs:47, :98).\n\nSequence: (1) request A reads `/metadata` `{ objects(paging:{first:1}) { ... } }`, `current()` gives revision R, `stale=None`; (2) request B, a forwarded `/metadata` mutation, calls `StateServing::stale` -> `mark_state_stale`; (3) A finishes `read()` and asks `newer_than` — `loaded` is still R, so `Ok(None)`, `break outcome`, and A answers 200 `x-eck-served: native` from a state the store has just marked stale. `Current::fresh()` is checked at the top of the loop only (state.rs:784), never after the read. Same root, second shape: `Loaded::as_marked` accepts `self.revision >= mark.revision` and takes `stale` from the *older* mark, so a `Current` can pair a state of revision R+1 with the stale flag of revision R.\n\nThe other interleavings the brief names hold up. The unknown outcome clears `loaded` while the commit task still owns `writing` (write.rs:432-441), so no stale `swap` can follow it (`swap` only writes into an existing `Loaded` whose revision is `made_from`). A model change always bumps the state revision inside the transaction (`step_in` compares generation, revision, model_revision and stale), so the `swap` guard and `as_marked` both catch it. The held-back read makes its last answer under `writing` (state.rs:801-817). `/rest` and `GetCurrentUser` hand one `Current` down (`run`, `member`, `ask_of`).\n\n## 2. A path that takes the model or the rights from a second moment\n\nNone among readers of permissions: `computed_of`/`computed_by`, `texts_of`, `ask_of`, `searched`, `Menu::shown` and `snapshot_of` (state.rs:853 binds the snapshot's `ask` to the state just loaded) all take the taken `Current`; `RoleInputs::read` runs per snapshot. The remaining second moment is the mark itself, #1.\n\n## 3. Where absent and null still differ\n\nOrdering is fixed (`IF p = NONE THEN NULL`). Two places remain: (a) `rows_from` (crm-exec/src/write.rs) deletes unknown *null* keys from `row.before` before it becomes the event's `before`, so the log says absent where the disk holds null while the previous event's `after` held the null — replay and mesh hash keep the null (still F08-4); (b) order.rs:395 normalises only when `term.leaf.nullable && !term.is_id()`, so a leaf the metadata calls non-nullable keeps `NONE` and `NULL` apart (unproven; I did not read how a composite part's `nullable` is built).\n\n## 4. Locks and memos\n\nNo inversion: every path takes `writing` before `loaded`, and `current()` takes only `loaded`. But `current()` holds `loaded.write()` across `read_workspace` and a snapshot build, so every concurrent reader (which needs `loaded.read()`) waits for a whole reload. The memos (`computed`, `search`, `texts`) are keyed on the snapshot or on (generation, model_revision), and a role or locale change raises `model_revision` (`raises_model`) — they do not outlive their model.\n\n## 5. A test that would pass with its fault\n\n`model_moves.rs` passes with #1: it never sends a `/metadata` read — the one entry without `settled` — only `/graphql` and `/rest`. No test drives a view write while the model moves, so #2 is unheld. `crm-store/tests/model.rs` injects `CommitFault` into `change_model` only; `apply`'s ambiguous commit (#3) is untested.\n\n## Not read\n\n`crm-exec::execute_write`/`ExecError` construction, `crm-import`, `crm-migrate`, `effects.rs`, `crm-state/{edit,copies}.rs`, `state/model.rs`, `stream.rs`, `identities.rs`, `rest/metadata.rs`, `crm-store/tests/{state,store,edit_probe,mark}.rs`, and the design document.\n\n## Requested checks\n\nRC1: in `eck/crates/crm-gateway/tests/model_moves.rs`, hook `ReadStage::Looked` once to `mark_state_stale(AT, \"a mutation\")` and send `rig.post(\"/metadata\", \"{ objects(paging:{first:1}) { edges { node { id } } } }\")`; run `cargo test -p crm-gateway --features test-hooks --test model_moves`. workspace-write, one file, ~5 min. Observation: a `Refused`/`Forward` naming "stale" would refute finding #1; today it is `Answer` with `x-eck-served: native`.\n\nRC2: extend `a_model_that_changes_every_time_is_refused_by_name` with `rig.post(\"/metadata\", \"mutation { createView(data: {name: \\\"v\\\"}) { id } }\")` under `hook(Taken, usize::MAX, turn)` and read `errors[0].extensions.code`. workspace-write, one file, ~5 min. Observation: `eck_unsupported` today (finding #2), `eck_model_moved` per invariant 2.",
  "findings": [
    {
      "severity": "major",
      "locations": [
        {"path": "eck/crates/crm-gateway/src/state.rs", "line": 423},
        {"path": "eck/crates/crm-gateway/src/state.rs", "line": 789},
        {"path": "eck/crates/crm-gateway/src/state.rs", "line": 784},
        {"path": "eck/crates/crm-gateway/src/state/settled.rs", "line": 98}
      ],
      "claim": "A `/metadata` state read answers without ever reading the store mark again after its last store read. `newer_than` (state.rs:423-437) only compares the in-memory `Loaded` with the `Current` the answer was made from and calls `current()` (the only mark reader) only when that in-memory copy moved; `Current::fresh()` is consulted at the top of the loop, before the read. The records/REST entries instead re-read the mark in `is_still` (settled.rs:98). So a `stale` mark written while a `/metadata` read runs - by the same gateway's forwarded mutation through `StateServing::stale`, by a second gateway, or by `crm-import`'s generation change - is never seen: the request answers 200 with `x-eck-served: native` from a state the store has just marked stale, contradicting state.rs's own 'Never a stale answer' and the brief's 'The outermost entry reads the mark once more ... before it answers, an error answer included'. Second shape of the same hole: `Loaded::as_marked` requires `self.revision >= mark.revision` and copies `stale` from that (older) mark, so a `Current` can pair a state of revision R+1 with `stale=None` read at revision R.",
      "trigger": "Request A (a `/metadata` objects read) calls `current()` and gets revision R, stale=None; concurrently request B forwards a `/metadata` mutation and writes the stale mark; A's `read()` finishes and `newer_than` sees an unchanged `loaded`, so A answers natively.",
      "evidence": [
        {"kind": "read-code", "reference": "eck/crates/crm-gateway/src/state.rs:423-437, 762-800", "observation": "`newer_than` compares `loaded` with `read` (generation, revision) and returns `Ok(None)` without touching the store when they match; `current()` is the only caller of `read_state_mark`; the loop checks `fresh()` only at its top."},
        {"kind": "read-code", "reference": "eck/crates/crm-gateway/src/state/settled.rs:47-106", "observation": "the records path uses `settled`, whose `is_still` re-reads the mark after `make` and whose `ModelStamp` includes `stale` - the contrast that shows the state path lacks the check."},
        {"kind": "read-code", "reference": "eck/crates/crm-gateway/src/state.rs:104-120", "observation": "`Loaded::as_marked` returns `Current { revision: self.revision, model_revision: self.model_revision, stale: mark.stale.clone() }`, i.e. the loaded state's revision with the mark's stale flag, on `self.revision >= mark.revision`."}
      ],
      "verification": "In `model_moves.rs`, hook `ReadStage::Looked` once to `store.mark_state_stale(AT, \"a mutation\")` and send a `/metadata` read, then read the HTTP answer.",
      "remedy": "Give the state-read branch the `settled` treatment: re-read the mark (`read_state_mark`) after the last store read, before the answer, and re-make the answer when generation, revision or `stale` differ - or wrap `decide`'s Query branch in a check equivalent to `is_still` keyed on (generation, revision, model_revision, stale). Also compare `Loaded::model_revision` with `mark.model_revision` in `as_marked` and take `stale` only from a mark not older than the loaded state.",
      "supersedes": ["F04-10"]
    },
    {
      "severity": "major",
      "locations": [
        {"path": "eck/crates/crm-gateway/src/state/write.rs", "line": 439},
        {"path": "eck/crates/crm-gateway/src/state/write.rs", "line": 449},
        {"path": "eck/crates/crm-gateway/src/state/settled.rs", "line": 38}
      ],
      "claim": "A view write that ran out of attempts or whose commit outcome is unknown is answered `by_name(...)`, i.e. `StateVerdict::Refused(refusal(..))` with `extensions.code: eck_unsupported` (HTTP 200 on `/metadata`), where invariant 2 names `eck_model_moved` for 'nothing was written' and `eck_written_answer_unread` for 'it may have landed, do not repeat'. `Unsettled::Moved` and `Unsettled::AnswerUnread` (settled.rs:38-56) hold the right words but are only reachable from the records path; a client that reads `eck_unsupported` ('not served natively') will reasonably retry the mutation, which for an unknown outcome can duplicate a view.",
      "trigger": "A `/metadata` view mutation (`createView`, `updateView`, a navigation-menu write) whose model changes on every attempt, or whose `write_state_change` returns `StateWriteError::Unknown`.",
      "evidence": [
        {"kind": "read-code", "reference": "eck/crates/crm-gateway/src/state/write.rs:430-452", "observation": "`Err(StateWriteError::Unknown(why)) => { warn!(...); return by_name(format!(\"{name}: the outcome of the write is unknown ...\")) }` and, after the loop, `by_name(format!(\"{name}: the stored state moved {MAX_ATTEMPTS} times ... it is refused, not guessed\"))`."},
        {"kind": "read-code", "reference": "eck/crates/crm-gateway/src/state/settled.rs:38-56", "observation": "`Unsettled::Moved.told()` is `eck_model_moved` and `Unsettled::AnswerUnread.told()` is `eck_written_answer_unread`, used only via `Native::failed`."},
        {"kind": "read-code", "reference": "eck/crates/crm-gateway/src/state/write.rs:230-236", "observation": "`by_name` always builds `StateVerdict::Refused(refusal(why))`."}
      ],
      "verification": "Send a `/metadata` view mutation under `hook(ReadStage::Taken, usize::MAX, turn)` and read `errors[0].extensions.code`.",
      "remedy": "Answer view writes from the same `Unsettled` vocabulary: `Moved` for attempt exhaustion, `AnswerUnread` for `StateWriteError::Unknown`, keeping `by_name` only for genuine non-support.",
      "supersedes": ["F09-4"]
    },
    {
      "severity": "major",
      "locations": [
        {"path": "eck/crates/crm-store/src/standalone.rs", "line": 755},
        {"path": "eck/crates/crm-gateway/src/native.rs", "line": null},
        {"path": "eck/crates/crm-gateway/src/state/settled.rs", "line": 81}
      ],
      "claim": "An ambiguous commit of a record batch is neither reconciled nor reported as unwritten-safe. `StandaloneStore::apply` ends with `tx.commit().await.map_err(db_error)?` - unlike `write_step`, which goes through `reconcile` and asks the mark for the change id - so a commit whose outcome is unknown comes back as `StoreError::Unavailable`/`Timeout`. The gateway maps exactly those two to `Wrote::Unclear` (native.rs, `handle_mutation`'s error match), and `settled` short-circuits `(_, Wrote::Unclear) => return Ok(answer)` (settled.rs:81) - so no model check is made and the client receives `eck_store_error`, not `eck_written_answer_unread`. The same `Unclear` arm is why `menu_follows` is never called for such a write (`soft_deleted` lives in `ExecError::AnswerUnread` only), so the navigation menu items of a record deleted by a request whose commit was unclear are never removed.",
      "trigger": "`apply` commits a `deleteThing`/`createThing` but `tx.commit()` reports a conflict/timeout (a real store, or `CommitFault`); the record may be written while the answer says the store failed.",
      "evidence": [
        {"kind": "read-code", "reference": "eck/crates/crm-store/src/standalone.rs:750-760", "observation": "`tx.commit().await.map_err(db_error)?;` then `self.remember(unknown); Ok(Applied{..})` - no mark re-read, in contrast with `write_step` + `reconcile` in standalone/state_write.rs:265-330."},
        {"kind": "read-code", "reference": "eck/crates/crm-gateway/src/native.rs (handle_mutation, error match)", "observation": "`ExecError::Store(StoreError::Unavailable(_) | StoreError::Timeout) => Wrote::Unclear`, all other errors `Wrote::Nothing`; `Wrote::Unclear` never calls `menu_follows`."},
        {"kind": "read-code", "reference": "eck/crates/crm-gateway/src/state/settled.rs:76-84", "observation": "`(Ok(true), _) | (_, Wrote::Unclear) => return Ok(answer)` - an unclear write is answered without the mark check."}
      ],
      "verification": "Inject `CommitFault::AfterCommitRereadFails` (or `ConflictAfterCommit`) into `apply` for a single `deleteThing` and read the answer's code and the record's state.",
      "remedy": "Reconcile `apply`'s commit the way `write_step` does (re-read the mark/row revisions and report `Applied` when the batch landed), and map an unreconciled outcome to `ExecError::AnswerUnread` so the gateway answers `eck_written_answer_unread` and still removes the menu items.",
      "supersedes": ["F07-6"]
    },
    {
      "severity": "minor",
      "locations": [
        {"path": "eck/crates/crm-gateway/src/state/deleted_records.rs", "line": 61},
        {"path": "eck/crates/crm-gateway/src/state/deleted_records.rs", "line": 95}
      ],
      "claim": "`remove_items_of` gives up after `MAX_ATTEMPTS` and reports it only as a warning in a detached task: the delete has already been answered 200 to the client, and the menu items of the deleted record stay for good (nothing re-scans them later). The reference does this in a job with no such bound, so 'the items go with the record' - which the module promises - is only usually true under contention.",
      "trigger": "Four consecutive `Moved` outcomes while removing menu items (a gateway issuing view writes or change_model in a loop) after a successful `deleteThing`.",
      "evidence": [
        {"kind": "read-code", "reference": "eck/crates/crm-gateway/src/state/deleted_records.rs:40-97", "observation": "`records_deleted` spawns `remove_items_of`, whose loop over `0..MAX_ATTEMPTS` ends with `Err(\"the stored state moved each time\")`, and the caller only `warn!(\"the navigation menu items of deleted records stay\")`."}
      ],
      "verification": "Raise the view-write rate (a hook turning the model every time) during a `deleteThing` of a menu-pinned record and re-read `navigationMenuItems` after the delete.",
      "remedy": "Queue the outstanding (workspace, record-ids) removals and retry them on the next state read or write instead of dropping them, or let the delete's answer carry the removal when it cannot be made.",
      "supersedes": []
    },
    {
      "severity": "minor",
      "locations": [
        {"path": "eck/crates/crm-gateway/tests/model_moves.rs", "line": 439},
        {"path": "eck/crates/crm-store/tests/model.rs", "line": 340}
      ],
      "claim": "The tests do not cover the two paths that carry the open defects: `model_moves.rs` exercises only `/graphql` and `/rest/things`, never a `/metadata` state read (the one entry that has no `settled`) and never a view write, so findings #1 and #2 pass unnoticed; `crm-store/tests/model.rs` injects `CommitFault` only into `change_model`, so `apply`'s unreconciled commit (#3) and its `Wrote::Unclear` consequence are untested. The record-write tests do prove their named faults otherwise: `taken == 1` + one record for 'never made again', `taken == 2` + 3 events for 'made again and written once'.",
      "trigger": "Reintroduce either defect and run the suites: they stay green.",
      "evidence": [
        {"kind": "read-code", "reference": "eck/crates/crm-gateway/tests/model_moves.rs (whole file)", "observation": "`rig.ask` posts `/graphql`, `rig.rest` gets `/rest/things`, `post(\"/metadata\", ...)` appears only in the helper's signature (endpoint parameter) - every test uses one of the first two."},
        {"kind": "read-code", "reference": "eck/crates/crm-store/tests/model.rs:300-360", "observation": "`inject_commit_fault` is used five times, all around `store.change_model`; `records_are_written_only_from_the_model_they_were_made_from` calls `apply` with no injected fault."}
      ],
      "verification": "Run `cargo test -p crm-gateway --features test-hooks --test model_moves` and `cargo test -p crm-store --test model` and list the requests each test sends.",
      "remedy": "Add a `/metadata` read case under `ReadStage::Looked` with `mark_state_stale`, a view-write case under `Taken` with a moving model, and an `apply` case with `CommitFault::ConflictAfterCommit`.",
      "supersedes": []
    }
  ],
  "prior_findings": [
    {"id": "F03-1", "status": "fixed", "note": "`run_view_write` takes `writing`, then `current()`, then `callers.view_caller(&current)`, and a `Moved` retry recomputes both from a fresh `Current` (write.rs:296-410)."},
    {"id": "F03-2", "status": "fixed", "note": "A view write UPSERTs only `crm_state_control:current` from its own rows; the made/removed/withheld lists live in the separate model row that a view write never touches (state_write.rs:445-470). The read side is F07-5."},
    {"id": "F03-3", "status": "fixed", "note": "`raises_model` is keyed per entity type and per root field, and a type or root on neither list is refused by name (model.rs:171-198)."},
    {"id": "F03-4", "status": "not-checked", "note": "crm-import not read."},
    {"id": "F03-5", "status": "not-checked", "note": "record-event payload sizes not measured; the state journal writes one event per changed row."},
    {"id": "F03-6", "status": "not-checked", "note": "`ModelRow.withheld` exists; no reader of it found in the snapshot path (F07-5)."},
    {"id": "F03-7", "status": "fixed", "note": "`StateMark::from_data` reads a mark of version 1 and defaults `model_revision` to 0 when absent (state.rs:286-292)."},
    {"id": "F03-8", "status": "not-checked", "note": "rule semantics (Fill/MapValues/Move) are step 7d."},
    {"id": "F03-9", "status": "not-checked", "note": "step-5 doc test not read."},
    {"id": "F03-10", "status": "not-checked", "note": "crm-migrate and the fill path not read."},
    {"id": "F04-1", "status": "fixed", "note": "order.rs emits `(IF p = NONE THEN NULL ELSE p END) AS crm_v<i>` and the null test `(p = NONE OR p = NULL)`; the text-key path maps `None | Some(Null)` to `None`."},
    {"id": "F04-2", "status": "fixed", "note": "`unmoved` compares generation, model_revision and stale inside the transaction; `computed_by` refuses a stale state before any record write; `crm-store/tests/model.rs` asserts it."},
    {"id": "F04-3", "status": "still-open", "note": "an empty batch still returns before the mark is read, and a read is one `settled` attempt whose store reads are not atomic - `is_still` compares only the model, so a multi-read query can still span two revisions of records; the AnswerUnread half is now the `ctx.written` mechanism."},
    {"id": "F04-4", "status": "fixed", "note": "`Startup::current_user` runs under `settled` and `current_user_of`/`member`/`ask_of` take the one `Current`; `Callers::view_caller(&Current)`."},
    {"id": "F04-5", "status": "not-checked", "note": "three-phase fill/drop is step 7d."},
    {"id": "F04-6", "status": "not-checked", "note": "rule vocabulary not exercised."},
    {"id": "F04-7", "status": "still-open", "note": "`swap` can no longer re-populate a cleared `loaded`, but `Loaded`/`Current` still hold no model row: `snapshot_of` is given only `stored.import`, so nothing in the serving path reads made/removed/withheld."},
    {"id": "F04-8", "status": "not-checked", "note": "record-event amplification not measured."},
    {"id": "F04-9", "status": "not-checked", "note": "merge order and flags not re-checked."},
    {"id": "F04-10", "status": "fixed", "note": "the reload reuses `l.snapshot` when generation and model_revision match, so a race with a view write costs a state re-read, not a snapshot rebuild; the state re-read remains and is latency only."},
    {"id": "F05-1", "status": "still-open", "note": "publish recheck of NoDuplicates/NoNulls with no abort path is step 7d."},
    {"id": "F05-2", "status": "fixed", "note": "`ExecError::ModelMoved` is mapped in `Native::failed` and `settled` re-makes the request when `Wrote::Nothing`; `records_are_written_only_from_the_model_they_were_made_from` and `model_moves.rs` cover it."},
    {"id": "F05-3", "status": "fixed", "note": "`snapshot_of`'s `ask` is closed over the state just loaded (state.rs:853-860), and `RoleInputs::read` runs inside that closure."},
    {"id": "F05-4", "status": "fixed", "note": "`model_revision` defaults to 0 for a mark written before it existed."},
    {"id": "F05-5", "status": "not-checked", "note": "crm_event consumers not enumerated."},
    {"id": "F05-6", "status": "still-open", "note": "no query-site audit for NULL-without-NONE; the mesh normaliser not read."},
    {"id": "F05-7", "status": "not-checked", "note": "crash table; announce outcome is `ModelError::Unknown` in the store, the caller side is 7d."},
    {"id": "F05-8", "status": "not-checked", "note": "type/composite/relation-target rule gaps not re-checked."},
    {"id": "F05-9", "status": "not-checked", "note": "rollout notes not checked."},
    {"id": "F05-10", "status": "fixed", "note": "a model move during a read is caught by `settled`'s mark check for /graphql and /rest and the request is re-made; the /metadata side is finding #1."},
    {"id": "F07-1", "status": "not-checked", "note": "MorphTail/Field-stub plan checks are 7d."},
    {"id": "F07-2", "status": "not-checked", "note": "Plan/StateEdit contract not read (state/model.rs not read)."},
    {"id": "F07-3", "status": "not-checked", "note": "checks 1-5 not read."},
    {"id": "F07-4", "status": "still-open", "note": "`canonicalize` rejects an unknown key and `rows_from` strips unknown nulls from `row.before` before it, which settles item (3); items (1) log divergence, (2) `{}` vs null and (4) the query-site audit remain."},
    {"id": "F07-5", "status": "still-open", "note": "`struct Loaded` still carries only generation, revision, model_revision, state, snapshot - no crm_state_control:model and no import mark - and nothing in the serving path reads the model row."},
    {"id": "F07-6", "status": "still-open", "note": "`Executed.committed` and `ctx.written` now distinguish written from not; the `Unclear` path still skips `menu_follows` and still answers a plain store error (finding #3), and a 0-row bulk write is retried only via `settled`'s model check."},
    {"id": "F07-7", "status": "not-checked", "note": "check_unique and the rule edges not read."},
    {"id": "F07-8", "status": "not-checked", "note": "size counting is in the design/7d."},
    {"id": "F07-9", "status": "not-checked", "note": "`known_tables` refresh after `reconcile` not read."},
    {"id": "F08-1", "status": "fixed", "note": "`ModelChange`, `ModelExpected`, `StateRows`, `ModelRow`, `ModelChanged`, `ModelError` are defined in crm-store/src/model.rs."},
    {"id": "F08-2", "status": "not-checked", "note": "copy checks not read."},
    {"id": "F08-3", "status": "not-checked", "note": "no check ties RecordEdit/tables/control to the definition diff; not read."},
    {"id": "F08-4", "status": "still-open", "note": "`rows_from` records absent where the row holds null, so a replay or a mesh hash keeps the null (see Q3)."},
    {"id": "F08-5", "status": "still-open", "note": "the store reconciles an unknown commit through `mark.change`, but the caller's answer for `ModelError::Unknown` is still step 7d."},
    {"id": "F08-6", "status": "not-checked", "note": "model row lifecycle not traced."},
    {"id": "F08-7", "status": "not-checked", "note": "size limit accounting not checked."},
    {"id": "F08-8", "status": "not-checked", "note": "answer projection not checked."},
    {"id": "F08-9", "status": "not-checked", "note": "replay contract not checked."},
    {"id": "F08-10", "status": "not-checked", "note": "NoNulls on composites not read."},
    {"id": "F09-1", "status": "not-checked", "note": "who judges a model mutation's permission is 7d."},
    {"id": "F09-2", "status": "not-checked", "note": "the four uncaught planner mistakes not tested here."},
    {"id": "F09-3", "status": "not-checked", "note": "Move onto a non-empty key and composite emptiness are rule semantics."},
    {"id": "F09-4", "status": "still-open", "note": "the view-write path still answers `eck_unsupported` for `Moved`/`Unknown` (finding #2); the model-change verdicts are 7d."},
    {"id": "F09-5", "status": "not-checked", "note": "check 4 and a failing effects reader not read."},
    {"id": "F09-6", "status": "fixed", "note": "`step_in` names the stale state as a `Fault(Unavailable)` and `crm-store/tests/model.rs` asserts a stale state is a Fault, not a move."},
    {"id": "F09-7", "status": "not-checked", "note": "the model row's ids are not validated against the definitions; not read."}
  ],
  "unproven": [
    "Whether a non-nullable composite part's ordering leaf sets `leaf.nullable`, which decides whether `NONE` and `NULL` still sort apart there.",
    "Whether anything in the serving path reads the model row (`crm_state_control:model`); `snapshot_of` was passed only the import mark, but I did not read `read_workspace`.",
    "Whether `crm-exec::execute_write` converts a post-commit `load_around` failure into `ExecError::AnswerUnread`; `ctx.written` exists and is set after `apply`, but the conversion site was not read.",
    "The exact line numbers for the `Wrote::Unclear` arm in `native.rs` and for `rows_from` in `crm-exec/src/write.rs`.",
    "The size of the interleaving windows in finding #1 under the real store (a reload is seconds, a read is milliseconds)."
  ],
  "first_run_checklist": []
}
